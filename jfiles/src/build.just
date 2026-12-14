import "../common.just"

# === CODEGEN / INTEROP ===

# Regenerate the OpenAPI contract (crates/api/openapi.json) and its TypeScript types
gen-api:
  cd {{ROOT}} && bun run gen:api

# Sync generated WASM TypeScript definitions into app/lib
gen-wasm-types:
  cd {{ROOT}} && cp public/wasm/rust_next_wasm.d.ts app/lib/wasm.gen.d.ts

# Next.js route + env types (next-env.d.ts, .next/types)
gen-next:
  cd {{ROOT}} && bunx next typegen

# Protobuf code goes first (the Rust crates compile it); the rest runs in parallel.
# Regenerate every generated file: protobuf, OpenAPI contract + API types, WASM types, Next.js types
gen: gen-proto _gen-rest

[parallel]
_gen-rest: gen-api build-wasm-dev gen-next

alias gen-types := gen

# Fail if any committed generated file is stale (the same checks CI runs)
[parallel]
check-gen: check-openapi check-api-types check-wasm-types check-proto-gen

# Fail if crates/api/openapi.json drifts from the handlers
check-openapi:
  cd {{ROOT}} && cargo test --quiet -p rust-next-api openapi_contract_is_up_to_date

# Fail if app/lib/wasm.gen.d.ts drifts from the WASM exports (builds into a temp dir)
check-wasm-types:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  out=$(mktemp -d)
  trap 'rm -rf "$out"' EXIT
  wasm-pack --quiet build wasm --target web --out-dir "$out" --dev
  diff -u app/lib/wasm.gen.d.ts "$out/rust_next_wasm.d.ts" || {
    echo "app/lib/wasm.gen.d.ts is out of date. Run: just src gen"
    exit 1
  }

# Fail if app/lib/api.gen.d.ts drifts from crates/api/openapi.json (needs no Rust build)
check-api-types:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  tmp=$(mktemp)
  trap 'rm -f "$tmp"' EXIT
  bunx openapi-typescript crates/api/openapi.json --output "$tmp" >/dev/null
  diff -u app/lib/api.gen.d.ts "$tmp" || {
    echo "app/lib/api.gen.d.ts is out of date. Run: just src gen"
    exit 1
  }

# === BUILD ===

# Internal helper: build WASM with given wasm-pack profile flag (--dev | --release)
_build-wasm flag:
  cd {{ROOT}} && wasm-pack build wasm --target web --out-dir ../public/wasm {{flag}}
  cd {{ROOT}} && cp public/wasm/rust_next_wasm.d.ts app/lib/wasm.gen.d.ts

# Build the Rust workspace (release profile: thin LTO, quick to build)
build:
  cd {{ROOT}} && cargo build --release

# Build WASM module (size-optimized release) and sync TypeScript types
build-wasm: (_build-wasm "--release")

# Build WASM module (dev, faster) and sync TypeScript types
build-wasm-dev: (_build-wasm "--dev")

# Build the API server binary (release profile)
build-api:
  cd {{ROOT}} && cargo build --release -p rust-next-server --bin server

# Build the API server for shipping (dist profile: fat LTO, 1 codegen unit) -> target/dist/server
build-dist:
  cd {{ROOT}} && cargo build --profile dist -p rust-next-server --bin server

# Build the shipping API server optimized for the current host CPU -> target/dist/server
build-native:
  cd {{ROOT}} && RUSTFLAGS="-C target-cpu=native" cargo build --profile dist -p rust-next-server --bin server

# Build the shipping API server with Profile-Guided Optimization (requires llvm-tools)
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
  build() { cargo build --profile dist -p rust-next-server --bin server; }
  echo "1/3 Building instrumented binary..."
  RUSTFLAGS="-Cprofile-generate=${pgo_dir}" build
  echo "2/3 Collecting profile data..."
  APP_MODE=api-only HOST=127.0.0.1 SERVER_PORT=18089 RATE_LIMIT_PER_SECOND=1000 RATE_LIMIT_BURST=1000 \
    ./target/dist/server >/dev/null 2>&1 &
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
  RUSTFLAGS="-Cprofile-use=${pgo_dir}/merged.profdata -Cllvm-args=-pgo-warn-missing-function" build
  echo "PGO build complete: {{ROOT}}/target/dist/server"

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
  cd {{ROOT}} && cargo build --profile dist -p rust-next-server --features embed-frontend --bin server
  @echo ""
  @echo "Single-binary build complete: {{ROOT}}/target/dist/server"

# Internal: WASM, then API types, then the Next.js bundle that copies them in
_build-web: build-wasm gen-api build-frontend

# Build everything for production (full mode); the server builds alongside the web bundle
[parallel]
build-all: build-api _build-web
  @echo ""
  @echo "Production build complete!"
  @echo "  API binary:  {{ROOT}}/target/release/server"
  @echo "  WASM:        {{ROOT}}/public/wasm/"
  @echo "  Frontend:    {{ROOT}}/.next/standalone/"
  @echo ""
  @echo "Run with: just src start-prod"

# Cold-build timing report of the server (target/cargo-timings/cargo-timing.html)
timings:
  cd {{ROOT}} && cargo build -p rust-next-server --timings

# === QUALITY / CI ===

# Check Rust workspace without building
check:
  cd {{ROOT}} && cargo check --workspace --all-targets

# Type-check TypeScript (generates Next.js route/env types first, so it works on a fresh clone)
typecheck:
  cd {{ROOT}} && bun run typecheck

# Clippy flags reach only workspace crates, so the second pass lints release-only code without
# re-checking every dependency under a second profile.
# Clippy with debug assertions on (dev code), then off (release-only code)
clippy:
  cd {{ROOT}} && cargo clippy --workspace --all-targets -- -D warnings
  cd {{ROOT}} && cargo clippy --workspace --all-targets -- -D warnings -C debug-assertions=off

# Run all linters (Rust clippy + ESLint + TypeScript)
lint: clippy lint-web

# ESLint + TypeScript
lint-web:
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

# Check Rust + TOML formatting
fmt-check-rust:
  cd {{ROOT}} && cargo fmt --check --all
  cd {{ROOT}} && taplo fmt --check

# Check TS/JS/JSON/Markdown formatting
fmt-check-web:
  cd {{ROOT}} && bun run format:check

# Check formatting and linting without making changes
fmt-check: fmt-check-rust fmt-check-web lint

# Rust half of CI: formatting, both clippy passes, tests (incl. the OpenAPI contract test)
[parallel]
ci-rust: fmt-check-rust clippy test

# Web half of CI: formatting, lint, types, unit tests, OpenAPI -> TypeScript drift
ci-web: fmt-check-web lint-web test-ui check-api-types

# Full local CI; the Rust, web, WASM and protobuf checks run in parallel
[parallel]
ci: ci-rust ci-web check-wasm-types proto-check check-proto-gen
  @echo "CI checks passed!"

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

# Build Docker image (profile: dist = fat LTO, release = thin LTO and faster to build)
docker profile="dist":
  cd {{ROOT}} && docker build --build-arg CARGO_PROFILE={{profile}} -t rust-next .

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
