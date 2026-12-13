import "../common.just"

# === FULL MODE (default) ===

# Run full-stack development (Rust proxy + Next.js dev + WASM + OpenAPI types)
dev: gen-types
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  trap 'kill 0' SIGINT
  {{DOTENVX}} bash -c 'FRONTEND_HOST=${FRONTEND_HOST:-127.0.0.1} exec bun run dev' 2>&1 | sed 's/^/[WEB] /' &
  sleep 2
  {{DOTENVX}} cargo run --bin server 2>&1 | sed 's/^/[RUST] /' &
  wait

# Run production (assumes already built)
start-prod:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  trap 'kill 0' SIGINT
  {{DOTENVX}} bash -c 'HOSTNAME=${FRONTEND_HOST:-127.0.0.1} exec bun ./.next/standalone/server.js' 2>&1 | sed 's/^/[WEB] /' &
  sleep 2
  {{DOTENVX}} ./target/release/server 2>&1 | sed 's/^/[RUST] /' &
  wait

# Build and run full-stack production
prod: build-all start-prod

# === API-ONLY MODE ===

# Run API-only development (Rust API server only)
api:
  cd {{ROOT}} && APP_MODE=api-only {{DOTENVX}} cargo run --bin server

# Run API server in release mode
api-release:
  cd {{ROOT}} && APP_MODE=api-only {{DOTENVX}} cargo run --bin server --release

# Print the generated OpenAPI JSON spec
openapi:
  cd {{ROOT}} && cargo run --quiet --bin export_openapi

# === FRONTEND-ONLY ===

# Run Next.js dev server only
frontend:
  cd {{ROOT}} && APP_MODE=api-only {{DOTENVX}} bun run dev

# Run Next.js production server
frontend-prod:
  cd {{ROOT}} && {{DOTENVX}} bun run start

# === STATIC MODE (WASM + Next.js, no Rust server) ===

# Run static mode development (WASM + Next.js)
dev-static: build-wasm-dev
  cd {{ROOT}} && {{DOTENVX}} bun run dev
