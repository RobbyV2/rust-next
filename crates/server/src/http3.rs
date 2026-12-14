//! HTTP/3 over QUIC (feature `http3`): quinn + h3 on the same port as the HTTPS listener (UDP),
//! serving the same `Router`. Browsers discover it through the `Alt-Svc` header on HTTPS responses.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, Response, StatusCode},
};
use bytes::{Buf, Bytes, BytesMut};
use h3::server::RequestStream;
use http_body_util::BodyExt;
use tower::ServiceExt;

/// `Alt-Svc` value advertising HTTP/3 on `port` for a day.
pub fn alt_svc(port: u16) -> String {
    format!("h3=\":{port}\"; ma=86400")
}

/// Serves `app` over HTTP/3 on UDP `addr` until `shutdown` resolves. Request bodies are buffered
/// up to `max_body_bytes` (larger ones get `413`), matching the HTTP/1 and HTTP/2 limit.
pub async fn serve(
    addr: SocketAddr,
    app: Router,
    tls: rustls::ServerConfig,
    max_body_bytes: usize,
    shutdown: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let quic = quinn::crypto::rustls::QuicServerConfig::try_from(tls)
        .context("TLS config is not usable for QUIC (TLS 1.3 required)")?;
    let endpoint = quinn::Endpoint::server(quinn::ServerConfig::with_crypto(Arc::new(quic)), addr)
        .with_context(|| format!("binding HTTP/3 (UDP) on {addr}"))?;
    let mut shutdown = std::pin::pin!(shutdown);

    loop {
        let incoming = tokio::select! {
            incoming = endpoint.accept() => match incoming {
                Some(incoming) => incoming,
                None => break,
            },
            () = &mut shutdown => break,
        };
        let app = app.clone();
        tokio::spawn(async move {
            let peer = incoming.remote_address();
            if let Err(err) = connection(incoming, peer, app, max_body_bytes).await {
                tracing::debug!(%peer, "HTTP/3 connection ended: {err:#}");
            }
        });
    }

    endpoint.close(0u32.into(), b"server shutting down");
    endpoint.wait_idle().await;
    Ok(())
}

async fn connection(
    incoming: quinn::Incoming,
    peer: SocketAddr,
    app: Router,
    max_body_bytes: usize,
) -> anyhow::Result<()> {
    let conn = incoming.await?;
    let mut h3 = h3::server::builder()
        .build::<_, Bytes>(h3_quinn::Connection::new(conn))
        .await?;
    while let Some(resolver) = h3.accept().await? {
        let app = app.clone();
        tokio::spawn(async move {
            let result = async {
                let (head, stream) = resolver.resolve_request().await?;
                request(head, stream, peer, app, max_body_bytes).await
            };
            if let Err(err) = result.await {
                tracing::debug!(%peer, "HTTP/3 request failed: {err:#}");
            }
        });
    }
    Ok(())
}

async fn request<S>(
    head: Request<()>,
    mut stream: RequestStream<S, Bytes>,
    peer: SocketAddr,
    app: Router,
    max_body_bytes: usize,
) -> anyhow::Result<()>
where
    S: h3::quic::BidiStream<Bytes>,
{
    let mut body = BytesMut::new();
    while let Some(mut chunk) = stream.recv_data().await? {
        if body.len() + chunk.remaining() > max_body_bytes {
            let res = Response::builder()
                .status(StatusCode::PAYLOAD_TOO_LARGE)
                .body(())?;
            stream.send_response(res).await?;
            return Ok(stream.finish().await?);
        }
        while chunk.has_remaining() {
            let bytes = chunk.chunk();
            body.extend_from_slice(bytes);
            let n = bytes.len();
            chunk.advance(n);
        }
    }

    let mut req = head.map(|()| Body::from(body.freeze()));
    req.extensions_mut().insert(ConnectInfo(peer));
    let (parts, mut res_body) = app.oneshot(req).await?.into_parts();

    stream
        .send_response(Response::from_parts(parts, ()))
        .await?;
    while let Some(frame) = res_body.frame().await {
        match frame?.into_data() {
            Ok(data) => stream.send_data(data).await?,
            Err(frame) => {
                if let Ok(trailers) = frame.into_trailers() {
                    stream.send_trailers(trailers).await?;
                }
            }
        }
    }
    Ok(stream.finish().await?)
}
