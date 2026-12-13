# syntax=docker/dockerfile:1.7

ARG BUN_VERSION=1.4.5
ARG WASM_PACK_VERSION=0.15.1

# Stage 1: Prepare Rust toolchain + cargo-chef + wasm-pack (no curl|sh)
FROM rust:slim-trixie AS chef
ARG WASM_PACK_VERSION
RUN rustup target add wasm32-unknown-unknown
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo install --locked cargo-chef \
    && cargo install --locked wasm-pack --version "${WASM_PACK_VERSION}"
WORKDIR /app

# Stage 2: Generate dependency recipe from workspace
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# Stage 3: Build dependencies + server + WASM
FROM chef AS rust-builder
COPY --from=planner /app/recipe.json recipe.json
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo chef cook --release --recipe-path recipe.json

COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release --bin server \
    && wasm-pack build wasm --target web --out-dir ../public/wasm --release

# Stage 4: Build Next.js
FROM oven/bun:${BUN_VERSION} AS js-builder
WORKDIR /app

COPY package.json bun.lock ./
RUN bun install --frozen-lockfile

COPY . ./
COPY --from=rust-builder /app/public/wasm ./public/wasm

RUN bun run build

# Stage 5: Minimal non-root runtime
FROM debian:trixie-slim
ARG BUN_VERSION
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
    && groupadd --system appuser && useradd --system --gid appuser --home /app appuser

COPY --from=js-builder /usr/local/bin/bun /usr/local/bin/bun

ENV NODE_ENV=production
ENV NEXT_TELEMETRY_DISABLED=1
ENV HOST=0.0.0.0
ENV SERVER_PORT=3000
ENV PORT=3001
ENV APP_MODE=full

COPY --from=js-builder --chown=appuser:appuser /app/.next/standalone ./
COPY --from=js-builder --chown=appuser:appuser /app/.next/static ./.next/static
COPY --from=js-builder --chown=appuser:appuser /app/public ./public
COPY --from=rust-builder --chown=appuser:appuser /app/target/release/server /app/server

EXPOSE 3000

RUN printf '#!/bin/sh\nset -e\n\nexport HOSTNAME="${FRONTEND_HOST:-127.0.0.1}"\n\nif [ "$APP_MODE" = "api-only" ]; then\n    exec ./server\nfi\n\nbun server.js &\nNEXT_PID=$!\ntrap "kill $NEXT_PID 2>/dev/null; exit" TERM INT\nsleep 1\n./server\nkill $NEXT_PID 2>/dev/null\n' > /app/start.sh \
    && chmod +x /app/start.sh \
    && chown appuser:appuser /app/start.sh

USER appuser

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://localhost:3000/api/health || exit 1

CMD ["/app/start.sh"]
