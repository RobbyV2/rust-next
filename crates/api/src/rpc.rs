//! ConnectRPC services for the schemas in `proto/`, served under `/rpc` over Connect and gRPC-Web
//! (binary or JSON), plus native gRPC when the server is built with the `http2` feature.
//!
//! Add a service: define it in `proto/`, run `just src gen`, implement the generated trait here,
//! and register it in [`router`].

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use rust_next_proto::connect::rustnext::v1::GreetService;
use rust_next_proto::proto::rustnext::v1::{GreetRequest, GreetResponse};
use rust_next_shared::format_greeting;

/// `rustnext.v1.GreetService`, backed by the same domain logic as `GET /api/greet/{name}`.
#[derive(Debug, Default)]
pub struct Greeter;

// Returning the concrete message type (instead of the trait's `impl Encodable<..>`) is the
// idiomatic connect-rust shape; rustc flags it as a refinement of the trait signature.
#[allow(refining_impl_trait)]
impl GreetService for Greeter {
    async fn greet(
        &self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GreetRequest>,
    ) -> ServiceResult<GreetResponse> {
        Response::ok(GreetResponse {
            message: format_greeting(request.name),
            ..Default::default()
        })
    }
}

/// Every ConnectRPC service.
pub fn router() -> connectrpc::Router {
    connectrpc::Router::new().add_service(Arc::new(Greeter))
}

/// Tower service for all ConnectRPC routes; the server mounts it with `nest_service("/rpc", ..)`.
pub fn service() -> connectrpc::ConnectRpcService {
    connectrpc::ConnectRpcService::new(router())
}
