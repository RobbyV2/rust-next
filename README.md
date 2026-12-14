# rust-next

Full-stack template: Rust (Axum + utoipa) + Next.js (App Router + Tailwind v4 + TanStack Query) + shared Rust/WASM domain logic, with end-to-end TypeScript IntelliSense.

## Modes

| Mode               | Architecture                                            |
| ------------------ | ------------------------------------------------------- |
| **full** (default) | Rust (`:3000`) serves `/api/*` and proxies `/*` to Next |
| **api-only**       | Rust API standalone; Next.js rewrites `/api/*` to it    |
| **static**         | Static Next.js export + client-side WASM (GitHub Pages) |

## Quick Start

Prerequisites: [Rust](https://rustup.rs/), [Bun](https://bun.sh/), [wasm-pack](https://wasm-bindgen.github.io/wasm-pack/installer/), [just](https://github.com/casey/just).

```bash
just src setup   # Install deps, .env.local, hooks, WASM, and API types
just src dev     # Start Next.js + Rust proxy on http://127.0.0.1:3000
```

Production / Docker:

```bash
just src build-all && just src start-prod
just src docker && just src docker-run
# Optional local backing services: docker compose --profile postgres --profile redis up
```

## Architecture & Interop

```
crates/shared   Domain types + `Validate` rules, compiled into the API and the browser WASM
crates/api      Handlers, DTOs, ports, ConnectRPC services, and the OpenAPI contract (`openapi.json`)
crates/proto    Generated protobuf messages + ConnectRPC stubs (from `proto/`)
crates/server   Config (CLI + env), middleware, rate limiting, Next.js proxy, `server` binary
proto/          Protobuf schemas (Buf workspace: `buf.yaml`, `buf.gen.yaml`)
wasm/           Browser WASM module (`wasm-pack`)
app/            Next.js App Router frontend
```

- **Shared Domain (`crates/shared`)**: Pure Rust types, business logic, and `Validate` rules compiled into both the Axum backend (`ValidatedJson<T>`) and browser WASM (`wasm/`).
- **HTTP API (`utoipa` -> `openapi-typescript` + `openapi-fetch` + `openapi-react-query`)**: Annotate handlers with `#[utoipa::path(operation_id = "...", ...)]`, register them in `crates/api/src/openapi.rs`, and run `just src gen` (or `just src gen-api` for the API alone). That rewrites the committed contract `crates/api/openapi.json` and `app/lib/api.gen.d.ts`; a Rust test and a CI step fail if either drifts. Use `api` (imperative) or `$api.useQuery(...)` (React Query) from `app/lib/api.ts`.
- **Protobuf / ConnectRPC (`proto/` -> `buffa` + `connectrpc` + `protobuf-es` + Connect-Web)**: Define services in `proto/`, run `just src gen`, implement the generated trait in `crates/api/src/rpc.rs`, and call it with `createClient(...)` or Connect Query's `useQuery(Service.method.x, ...)` (`app/lib/rpc.ts`). The server speaks Connect and gRPC-Web (binary or JSON) under `/rpc`, plus native gRPC with the `http2` feature (`cargo build -p rust-next-server --features http2`, Docker: `--build-arg CARGO_FEATURES=http2`). Generated Rust and TypeScript are committed; `buf lint`, `buf format`, `buf breaking` and a drift check run in CI. `buf` and `protoc-gen-es` come from `node_modules`; `just src proto-tools` installs the pinned, checksum-verified Rust plugins into `.tools/bin`.
- **WASM (`wasm-pack`)**: Export functions in `wasm/src/lib.rs`, run `just src build-wasm-dev`, and call `loadWasm()` (main thread) or `createWasmWorker()` (Web Worker) from `app/lib/wasm.ts`.
- **Plug-and-Play Ports (`crates/api/src/ports/`)**: Implement `DataStore` (SQL, NoSQL, Redis, SpacetimeDB, or remote API) and `AuthProvider` (JWT, sessions, OAuth, Clerk, etc.) and wire them via `AppState::with_store` / `AppState::with_auth` in `crates/server/src/bin/server.rs`. Protect routes by adding `AuthUser` to any handler; `/api/ready` checks `DataStore::health_check()`.
- **Transports (opt-in Cargo features on `rust-next-server`)**: plain HTTP/1.1 by default (deploy behind any proxy; `TRUSTED_PROXIES` recovers client IPs). `http2` adds h2c (native gRPC clients). `tls` serves HTTPS with HTTP/1.1 + HTTP/2 via ALPN (rustls + aws-lc-rs, post-quantum key exchange preferred) when `TLS_CERT`/`TLS_KEY` are set. `http3` adds HTTP/3 over QUIC (quinn + h3) on the same port (UDP), advertised with `Alt-Svc` so browsers upgrade on their own. Try it with `just src api-h3`; Docker: `--build-arg CARGO_FEATURES=http3`.
- **Observability**: gzip compression (plus Brotli for the embedded single binary), `x-request-id` tracing spans, `/api/health` + `/api/ready` probes, and JSON logs in release.

API docs: `/docs` (Next.js page rendering the committed contract, so it also works in the static export) and `/api/swagger-ui` (served by Rust, also in api-only mode; disable with `SWAGGER_UI=false`). Both load a pinned `swagger-ui-dist` release with Subresource Integrity hashes. The live spec is at `/api/openapi.json`.

## Configuration

Copy `.env.example` to `.env.local`. Every variable is also a CLI flag; `server --help` lists them all with defaults. Invalid values fail at startup.

| Variable                 | Default                         | Description                                         |
| ------------------------ | ------------------------------- | --------------------------------------------------- |
| `APP_MODE`               | `full`                          | `full` or `api-only`                                |
| `HOST` / `SERVER_PORT`   | `127.0.0.1` / `3000`            | Public Rust server bind address and port            |
| `FRONTEND_HOST` / `PORT` | `127.0.0.1` / `3001`            | Internal Next.js bind address and port              |
| `CORS_ORIGINS`           | _(same-origin / dev localhost)_ | `*` (no creds) or comma-separated allowlist         |
| `TRUSTED_PROXIES`        | _(none)_                        | Comma-separated trusted proxy IPs/CIDRs             |
| `RATE_LIMIT_PER_SECOND`  | `2`                             | `/api/*` token replenish rate per client IP         |
| `RATE_LIMIT_BURST`       | `10`                            | `/api/*` burst size per client IP                   |
| `REQUEST_TIMEOUT_SECS`   | `30`                            | `/api/*` request timeout                            |
| `MAX_BODY_BYTES`         | `1048576`                       | `/api/*` max request body size                      |
| `LOG_FORMAT`             | `pretty` (dev) / `json` (rel)   | Structured log output format                        |
| `RUST_LOG`               | `info`                          | Log filter, e.g. `warn,rust_next_server=debug`      |
| `SWAGGER_UI`             | `true`                          | Set `false` to disable `/api/swagger-ui`            |
| `TLS_CERT` / `TLS_KEY`   | _(unset)_                       | PEM cert chain + key: HTTPS (`tls`/`http3` feature) |
| `HTTP3`                  | `true`                          | Serve HTTP/3 when TLS is on (`http3` feature)       |

CLI example: `./target/release/server --host 0.0.0.0 --port 8080 --mode api-only`.

## Commands

Run `just --list` for all recipes. Common ones:

```bash
just src dev          # Full-stack dev
just src dev-static   # Static mode dev (WASM + Next.js)
just src gen          # Regenerate all generated files (protobuf, OpenAPI contract + TS types, WASM types, Next.js types)
just src check-gen    # Fail if any committed generated file is stale
just src proto-check  # buf lint + format check + breaking-change check against main
just src test-all     # Run Rust + frontend tests
just src fmt          # Auto-fix and format Rust, TOML, TS/JS
just src ci           # Full local CI: Rust (fmt, clippy, tests) and web (format, lint, types, tests) in parallel
just src build-dist   # Shipping build: fat LTO, 1 codegen unit (`release` is thin LTO and ~2x faster to build)
just src build-pgo    # Profile-Guided Optimization dist build
just src build-native # Host-CPU-native dist build
just src build-single # Single self-contained binary (Rust + embedded Next.js + WASM)
just src analyze      # Interactive Next.js bundle analyzer (Turbopack)
just src audit        # Dependency vulnerability audit
just src doctor       # Check installed toolchain versions
just src timings      # Cargo build timing report (what is slow, what is on the critical path)
just src dev-cert     # Localhost TLS certificate in .certs/ (mkcert if installed)
just src api-h3       # API over HTTPS + HTTP/3 with the dev certificate
```

## Build Speed

Cold builds are dominated by dependencies, so the dependency tree is kept small (every dependency is declared once in `[workspace.dependencies]` with minimal features), dependencies build without debuginfo, `release` uses thin LTO (fat LTO is reserved for `dist`), CI runs independent parallel jobs without compiling anything twice, generated code (OpenAPI, protobuf) is committed so no build script or protoc runs at build time, and the Docker build compiles the server, WASM, and Next.js in parallel with prebuilt tools. Check `just src timings` before adding a dependency.

Cold (empty `target/`) timings against the previous template, best of interleaved runs on a shared 24-core machine and pinned to 4 cores (GitHub runner size):

| Task                                    | 4 cores        | 24 cores       |
| --------------------------------------- | -------------- | -------------- |
| CI wall time (slowest parallel job)     | 75.5s -> 13.2s | 52.7s -> 10.8s |
| `cargo build --release` (server)        | 72.5s -> 27.1s | 51.4s -> 18.4s |
| `cargo build` (dev)                     | 29.8s -> 12.5s | 23.5s -> 13.7s |
| `cargo test --workspace`                | 33.5s -> 13.3s | 19.1s -> 12.7s |
| Clippy, debug + release-only code       |                | 28.0s -> 8.8s  |
| `just src ci`                           |                | 45.7s -> 17.3s |
| WASM release build                      | 12.4s -> 5.3s  | 10.3s -> 4.9s  |
| Docker image, `--no-cache` (downloads!) |                | 640s -> 170s   |
