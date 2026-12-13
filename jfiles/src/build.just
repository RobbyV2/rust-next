import "../common.just"

# === CODEGEN / INTEROP ===

# Generate TypeScript API types from Rust OpenAPI spec
gen-api:
  cd {{ROOT}} && bun run gen:api

# Sync generated WASM TypeScript definitions into app/lib
gen-wasm-types:
  cd {{ROOT}} && cp public/wasm/rust_next_wasm.d.ts app/lib/wasm.gen.d.ts

# Regenerate all backend -> frontend TypeScript definitions (OpenAPI + WASM)
gen-types: build-wasm-dev gen-api

# === BUILD ===

# Internal helper: build WASM with given wasm-pack profile flag (--dev | --release)
_build-wasm flag:
  cd {{ROOT}} && wasm-pack build wasm --target web --out-dir ../public/wasm {{flag}}
  cd {{ROOT}} && cp public/wasm/rust_next_wasm.d.ts app/lib/wasm.gen.d.ts

# Build Rust server for production
build:
  cd {{ROOT}} && cargo build --release

# Build WASM module (size-optimized release) and sync TypeScript types
build-wasm: (_build-wasm "--release")

# Build WASM module (dev, faster) and sync TypeScript types
build-wasm-dev: (_build-wasm "--dev")

# Build the API server binary
build-api:
  cd {{ROOT}} && cargo build --release --bin server

# Build the API server optimized for the current host CPU
build-native:
  cd {{ROOT}} && RUSTFLAGS="-C target-cpu=native" cargo build --release --bin server

# Build the API server with Profile-Guided Optimization (requires llvm-tools)
build-pgo:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  profdata=$(command -v llvm-profdata || find "$(rustc --print sysroot)" -name llvm-profdata -type f 2>/dev/null | head -n 1 || true)
  if [ -z "$profdata" ]; then
    echo "llvm-profdata not found. Install with: rustup component add llvm-tools"
    exit 1
  fi
  pgo_dir=$(mktemp -d)
  trap 'rm -rf "$pgo_dir"' EXIT
  echo "1/3 Building instrumented binary..."
  RUSTFLAGS="-Cprofile-generate=${pgo_dir}" cargo build --release --bin server
  echo "2/3 Collecting profile data..."
  APP_MODE=api-only HOST=127.0.0.1 SERVER_PORT=18089 RATE_LIMIT_PER_SECOND=1000 RATE_LIMIT_BURST=1000 \
    ./target/release/server >/dev/null 2>&1 &
  srv_pid=$!
  trap 'kill "$srv_pid" 2>/dev/null || true; rm -rf "$pgo_dir"' EXIT
  sleep 1
  for i in $(seq 1 50); do
    curl -fsS http://127.0.0.1:18089/api/health >/dev/null
    curl -fsS http://127.0.0.1:18089/api/ready >/dev/null
    curl -fsS http://127.0.0.1:18089/api/hello >/dev/null
    curl -fsS http://127.0.0.1:18089/api/greet/pgo >/dev/null
    curl -fsS "http://127.0.0.1:18089/api/search?q=rust" >/dev/null
    curl -fsS -X POST -H 'content-type: application/json' -d '{"name":"pgo"}' http://127.0.0.1:18089/api/create >/dev/null
  done
  kill -TERM "$srv_pid" 2>/dev/null || true
  wait "$srv_pid" 2>/dev/null || true
  "$profdata" merge -o "${pgo_dir}/merged.profdata" "${pgo_dir}"/*.profraw
  echo "3/3 Building PGO-optimized binary..."
  RUSTFLAGS="-Cprofile-use=${pgo_dir}/merged.profdata -Cllvm-args=-pgo-warn-missing-function" \
    cargo build --release --bin server
  echo "PGO build complete: {{ROOT}}/target/release/server"

# Build Next.js for production (standalone)
build-frontend:
  cd {{ROOT}} && bun run build
  @echo "Copying static assets for standalone build..."
  cd {{ROOT}} && cp -r .next/static .next/standalone/.next/static
  cd {{ROOT}} && cp -r public .next/standalone/public

# Build Next.js for GitHub Pages (static export)
build-pages:
  cd {{ROOT}} && GITHUB_PAGES=true bun run build

# Analyze Next.js client/server bundle sizes (Turbopack interactive UI)
analyze:
  cd {{ROOT}} && bun run analyze

# Build a single self-contained binary (Rust API + embedded static Next.js + WASM)
build-single: build-wasm gen-api build-pages
  cd {{ROOT}} && cargo build --profile dist --features embed-frontend --bin server
  @echo ""
  @echo "Single-binary build complete: {{ROOT}}/target/dist/server"

# Build everything for production (full mode)
build-all: build-wasm gen-api build-api build-frontend
  @echo ""
  @echo "Production build complete!"
  @echo "  API binary:  {{ROOT}}/target/release/server"
  @echo "  WASM:        {{ROOT}}/public/wasm/"
  @echo "  Frontend:    {{ROOT}}/.next/standalone/"
  @echo ""
  @echo "Run with: just src start-prod"

# === QUALITY / CI ===

# Check Rust workspace without building
check:
  cd {{ROOT}} && cargo check --workspace --all-targets

# Type-check TypeScript
typecheck:
  cd {{ROOT}} && bun run typecheck

# Run all linters (Rust clippy + ESLint + TypeScript)
lint:
  cd {{ROOT}} && cargo clippy --workspace --all-targets -- -D warnings
  cd {{ROOT}} && bun run lint
  cd {{ROOT}} && bun run typecheck

# Format Rust only
fmt-rust:
  cd {{ROOT}} && cargo clippy --workspace --all-targets --fix --allow-dirty -- -D warnings
  cd {{ROOT}} && cargo fmt --all
  cd {{ROOT}} && taplo fmt

# Format TypeScript/frontend only
fmt-ts:
  cd {{ROOT}} && bun run lint -- --fix
  cd {{ROOT}} && bun run format

# Format and auto-fix all code
fmt: fmt-rust fmt-ts

# Check formatting and linting without making changes
fmt-check: lint
  cd {{ROOT}} && cargo fmt --check --all
  cd {{ROOT}} && taplo fmt --check
  cd {{ROOT}} && bun run format:check

# Full local CI check (formatting, linting, typecheck, tests, OpenAPI sync)
ci: fmt-check test-all
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' EXIT
  cargo run --quiet --bin export_openapi | bunx openapi-typescript --output "$tmp" >/dev/null
  diff -u app/lib/api.gen.d.ts "$tmp" || {
    echo "app/lib/api.gen.d.ts is out of date. Run: just src gen-api"
    exit 1
  }
  echo "CI checks passed!"

# === DEPENDENCIES & SECURITY ===

# Audit JS and Rust dependencies for known vulnerabilities
audit:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  bun audit
  if command -v cargo-audit >/dev/null 2>&1; then
    cargo audit
  else
    echo "Note: install cargo-audit for Rust CVE scanning (cargo install cargo-audit)"
  fi

# Check outdated JS and Rust dependencies
outdated:
  cd {{ROOT}} && bun outdated || true
  cd {{ROOT}} && cargo update --dry-run --verbose

# Update JS and Rust dependencies within semver ranges
update-deps:
  cd {{ROOT}} && bun update
  cd {{ROOT}} && cargo update

# === DOCKER ===

# Build Docker image
docker:
  cd {{ROOT}} && docker build -t rust-next .

# Run Docker container
docker-run:
  cd {{ROOT}} && docker compose up

# Run Docker container (detached)
docker-up:
  cd {{ROOT}} && docker compose up -d

# Stop Docker container
docker-down:
  cd {{ROOT}} && docker compose down

# === CLEAN ===

# Clean build artifacts
clean:
  cd {{ROOT}} && cargo clean
  cd {{ROOT}} && rm -rf .next out node_modules/.cache public/wasm
