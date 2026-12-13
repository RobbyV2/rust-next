# rust-next

Full-stack template: Rust (Axum + utoipa) + Next.js (App Router + Tailwind v4 + TanStack Query) + shared Rust/WASM domain logic, with end-to-end TypeScript IntelliSense.

## Modes

| Mode               | Architecture                                            |
| ------------------ | ------------------------------------------------------- |
| **full** (default) | Rust (`:3000`) serves `/api/*` and proxies `/*` to Next |
| **api-only**       | Rust API standalone; Next.js rewrites `/api/*` to it    |
| **static**         | Static Next.js export + client-side WASM (GitHub Pages) |

## Quick Start

Prerequisites: [Rust](https://rustup.rs/), [Bun](https://bun.sh/), [wasm-pack](https://rustwasm.github.io/wasm-pack/installer/), [just](https://github.com/casey/just).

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

- **Shared Domain (`crates/shared`)**: Pure Rust types, business logic, and `Validate` rules compiled into both the Axum backend (`ValidatedJson<T>`) and browser WASM (`wasm/`).
- **HTTP API (`utoipa` -> `openapi-typescript` + `openapi-fetch` + `openapi-react-query`)**: Annotate handlers with `#[utoipa::path(operation_id = "...", ...)]`, register schemas in `src/api/openapi.rs`, and run `just src gen-api`. Use `api` (imperative) or `$api.useQuery(...)` (React Query) from `app/lib/api.ts`.
- **WASM (`wasm-pack`)**: Export functions in `wasm/src/lib.rs`, run `just src build-wasm-dev`, and call `loadWasm()` (main thread) or `createWasmWorker()` (Web Worker) from `app/lib/wasm.ts`.
- **Plug-and-Play Ports (`src/ports/`)**: Implement `DataStore` (SQL, NoSQL, Redis, SpacetimeDB, or remote API) and `AuthProvider` (JWT, sessions, OAuth, Clerk, etc.) and wire them via `AppState::with_store` / `AppState::with_auth` in `src/bin/server.rs`. Protect routes by adding `AuthUser` to any handler; `/api/ready` checks `DataStore::health_check()`.
- **Observability**: Brotli/gzip compression, `x-request-id` tracing spans, `/api/health` + `/api/ready` probes, and JSON logs in release.

Swagger UI is served at `/api/swagger-ui` (disable with `SWAGGER_UI=false`), and the spec at `/api/openapi.json`.

## Configuration

Copy `.env.example` to `.env.local`. Key variables:

| Variable                 | Default                         | Description                                 |
| ------------------------ | ------------------------------- | ------------------------------------------- |
| `APP_MODE`               | `full`                          | `full` or `api-only`                        |
| `HOST` / `SERVER_PORT`   | `127.0.0.1` / `3000`            | Public Rust server bind address and port    |
| `FRONTEND_HOST` / `PORT` | `127.0.0.1` / `3001`            | Internal Next.js bind address and port      |
| `CORS_ORIGINS`           | _(same-origin / dev localhost)_ | `*` (no creds) or comma-separated allowlist |
| `TRUSTED_PROXIES`        | _(none)_                        | Comma-separated trusted proxy IPs/CIDRs     |
| `RATE_LIMIT_PER_SECOND`  | `2`                             | `/api/*` token replenish rate per client IP |
| `RATE_LIMIT_BURST`       | `10`                            | `/api/*` burst size per client IP           |
| `REQUEST_TIMEOUT_SECS`   | `30`                            | `/api/*` request timeout                    |
| `MAX_BODY_BYTES`         | `1048576`                       | `/api/*` max request body size              |
| `LOG_FORMAT`             | `pretty` (dev) / `json` (rel)   | Structured log output format                |
| `SWAGGER_UI`             | `true`                          | Set `false` to disable `/api/swagger-ui`    |

CLI overrides: `./target/release/server --host 0.0.0.0 --port 8080 --mode api-only`.

## Commands

Run `just --list` for all recipes. Common ones:

```bash
just src dev          # Full-stack dev
just src dev-static   # Static mode dev (WASM + Next.js)
just src gen-types    # Sync OpenAPI + WASM TypeScript definitions
just src test-all     # Run Rust + frontend tests
just src fmt          # Auto-fix and format Rust, TOML, TS/JS
just src ci           # Full local CI check (fmt, lint, typecheck, tests, OpenAPI sync)
just src build-pgo    # Profile-Guided Optimization release build
just src build-native # Host-CPU-native release build
just src build-single # Single self-contained binary (Rust + embedded Next.js + WASM)
just src analyze      # Interactive Next.js bundle analyzer (Turbopack)
just src audit        # Dependency vulnerability audit
just src doctor       # Check installed toolchain versions
```
