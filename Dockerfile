# syntax=docker/dockerfile:1.7

# The server, WASM and Next.js stages are independent, so BuildKit builds them in parallel.
# Tools are pinned prebuilt binaries verified by checksum (no `cargo install`, no `curl | sh`),
# and cargo/bun caches live in cache mounts so warm rebuilds only recompile what changed.

ARG BUN_VERSION=1.4.5
ARG WASM_PACK_VERSION=0.15.1
ARG WASM_BINDGEN_VERSION=0.2.130
# `dist`: fat LTO + 1 codegen unit (max throughput). `release`: thin LTO, about half the build time.
ARG CARGO_PROFILE=dist
# Extra server features: `http2` (h2c for native gRPC), `tls` (HTTPS), `http3` (HTTPS + QUIC).
ARG CARGO_FEATURES=

FROM rust:slim-trixie AS rust
WORKDIR /app
ENV CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=always

# ---- Download and unpack every crate once, so the parallel server and WASM builds below only
# read the shared registry cache (two cargo processes unpacking into it at once collide).
FROM rust AS deps
RUN --mount=type=bind,source=Cargo.toml,target=Cargo.toml \
    --mount=type=bind,source=Cargo.lock,target=Cargo.lock \
    --mount=type=bind,source=crates,target=crates \
    --mount=type=bind,source=wasm,target=wasm \
    --mount=type=cache,id=rust-next-cargo-registry,target=/usr/local/cargo/registry \
    cargo metadata --locked --format-version 1 >/dev/null && touch /deps.ok

# ---- Server binary
FROM rust AS server
ARG CARGO_PROFILE
ARG CARGO_FEATURES
RUN --mount=type=bind,from=deps,source=/deps.ok,target=/tmp/deps.ok \
    --mount=type=bind,source=Cargo.toml,target=Cargo.toml \
    --mount=type=bind,source=Cargo.lock,target=Cargo.lock \
    --mount=type=bind,source=crates,target=crates \
    --mount=type=bind,source=wasm,target=wasm \
    --mount=type=cache,id=rust-next-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=rust-next-server-target,target=/app/target \
    cargo build --locked --profile "${CARGO_PROFILE}" -p rust-next-server --bin server \
      --features "${CARGO_FEATURES}" \
    && cp "target/${CARGO_PROFILE}/server" /usr/local/bin/server

# ---- WASM toolchain: prebuilt wasm-pack and wasm-bindgen per architecture, checksum-verified.
# wasm-bindgen must match the version in Cargo.lock (wasm-pack downloads one at build time otherwise).
FROM scratch AS wasm-tools-amd64
ARG WASM_PACK_VERSION
ARG WASM_BINDGEN_VERSION
ADD --checksum=sha256:410101009739b9d01c7d5affaaad6e9c9a24b4cba6791a4805db8e89b9bf7af2 \
    https://github.com/wasm-bindgen/wasm-pack/releases/download/v${WASM_PACK_VERSION}/wasm-pack-v${WASM_PACK_VERSION}-x86_64-unknown-linux-musl.tar.gz /wasm-pack.tar.gz
ADD --checksum=sha256:9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f \
    https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-x86_64-unknown-linux-musl.tar.gz /wasm-bindgen.tar.gz

FROM scratch AS wasm-tools-arm64
ARG WASM_PACK_VERSION
ARG WASM_BINDGEN_VERSION
ADD --checksum=sha256:7004853c7925ae1984033b5f25866ec604bbc921ef956d5e6c5595bc5af6d30c \
    https://github.com/wasm-bindgen/wasm-pack/releases/download/v${WASM_PACK_VERSION}/wasm-pack-v${WASM_PACK_VERSION}-aarch64-unknown-linux-musl.tar.gz /wasm-pack.tar.gz
ADD --checksum=sha256:99ffc93ce80081b91632e2b539b782821a8f3439ab0fddc645287462b2f55d3d \
    https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-aarch64-unknown-linux-musl.tar.gz /wasm-bindgen.tar.gz

FROM wasm-tools-${TARGETARCH} AS wasm-tools

# ---- WASM module. `--no-opt` skips wasm-opt, which wasm-pack would fetch as a ~120 MB binaryen
# download on every cold build to shave ~12 KB off this module; `just src build-wasm` still runs it.
FROM rust AS wasm
RUN rustup target add wasm32-unknown-unknown
RUN --mount=type=bind,from=wasm-tools,target=/tmp/tools \
    tar -xzf /tmp/tools/wasm-pack.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/wasm-pack' \
    && tar -xzf /tmp/tools/wasm-bindgen.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/wasm-bindgen'
RUN --mount=type=bind,from=deps,source=/deps.ok,target=/tmp/deps.ok \
    --mount=type=bind,source=Cargo.toml,target=Cargo.toml \
    --mount=type=bind,source=Cargo.lock,target=Cargo.lock \
    --mount=type=bind,source=crates,target=crates \
    --mount=type=bind,source=wasm,target=wasm,rw \
    --mount=type=cache,id=rust-next-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=rust-next-wasm-target,target=/app/target \
    wasm-pack build wasm --target web --out-dir /out/wasm --release --no-opt

# ---- Next.js standalone build (loads WASM at runtime, so it does not wait for the stage above)
FROM oven/bun:${BUN_VERSION} AS web
WORKDIR /app
COPY package.json bun.lock ./
# `dependencies` hold everything `next build` needs; devDependencies (lint, format, protobuf and
# OpenAPI codegen, ~200 MB) are skipped.
RUN --mount=type=cache,id=rust-next-bun,target=/root/.bun/install/cache \
    bun install --frozen-lockfile --production
COPY next.config.js postcss.config.mjs tsconfig.json ./
COPY crates/api/openapi.json ./crates/api/openapi.json
COPY app ./app
COPY public ./public
ENV NEXT_TELEMETRY_DISABLED=1
RUN bun x next build

# ---- Minimal non-root runtime
FROM debian:trixie-slim
WORKDIR /app

RUN groupadd --system appuser && useradd --system --gid appuser --home /app appuser

# Bun runs Next.js and the healthcheck; CA roots come from the bun image (no apt-get).
COPY --from=web /usr/local/bin/bun /usr/local/bin/bun
COPY --from=web /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt

ENV NODE_ENV=production
ENV NEXT_TELEMETRY_DISABLED=1
ENV HOST=0.0.0.0
ENV SERVER_PORT=3000
ENV PORT=3001
ENV APP_MODE=full

COPY --from=web --chown=appuser:appuser /app/.next/standalone ./
COPY --from=web --chown=appuser:appuser /app/.next/static ./.next/static
COPY --from=web --chown=appuser:appuser /app/public ./public
COPY --from=wasm --chown=appuser:appuser /out/wasm ./public/wasm
COPY --from=server --chown=appuser:appuser /usr/local/bin/server /app/server

EXPOSE 3000
# HTTP/3 (QUIC) when built with CARGO_FEATURES=http3 and run with TLS_CERT/TLS_KEY
EXPOSE 3000/udp

RUN printf '#!/bin/sh\nset -e\n\nexport HOSTNAME="${FRONTEND_HOST:-127.0.0.1}"\n\nif [ "$APP_MODE" = "api-only" ]; then\n    exec ./server\nfi\n\nbun server.js &\nNEXT_PID=$!\ntrap "kill $NEXT_PID 2>/dev/null; exit" TERM INT\nsleep 1\n./server\nkill $NEXT_PID 2>/dev/null\n' > /app/start.sh \
    && chmod +x /app/start.sh \
    && chown appuser:appuser /app/start.sh

USER appuser

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["bun", "-e", "fetch('http://127.0.0.1:3000/api/health').then(r => process.exit(r.ok ? 0 : 1), () => process.exit(1))"]

CMD ["/app/start.sh"]
