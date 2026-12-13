import "../common.just"

# Run all Rust workspace tests
test:
  cd {{ROOT}} && cargo test --workspace

# Run frontend unit tests
test-ui:
  cd {{ROOT}} && bun run test:ui

# Watch frontend unit tests
test-ui-watch:
  cd {{ROOT}} && bun test --watch app

# Run all backend and frontend tests
test-all: test test-ui

# Run WASM tests in headless Chrome
test-wasm:
  cd {{ROOT}} && wasm-pack test --headless --chrome wasm
