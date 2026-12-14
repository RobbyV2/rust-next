import "../common.just"

# === PROTOBUF / CONNECTRPC ===
# Schemas live in proto/ (Buf workspace: buf.yaml, buf.gen.yaml). `buf` and `protoc-gen-es` come
# from node_modules; the Rust protoc plugins are pinned prebuilt binaries in .tools/bin.

BUFFA_VERSION := "0.9.2"
CONNECT_RUST_VERSION := "0.10.0"

# Install the pinned Rust protoc plugins (buffa + connect-rust) into .tools/bin, checksum-verified
proto-tools:
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  bin=.tools/bin
  stamp="$bin/.versions"
  want="buffa={{BUFFA_VERSION}} connect-rust={{CONNECT_RUST_VERSION}}"
  if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$want" ]; then exit 0; fi
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) platform=linux-x86_64 ;;
    Linux-aarch64 | Linux-arm64) platform=linux-aarch64 ;;
    Darwin-x86_64) platform=darwin-x86_64 ;;
    Darwin-arm64 | Darwin-aarch64) platform=darwin-aarch64 ;;
    *) echo "No prebuilt protoc plugins for $(uname -sm); cargo install protoc-gen-buffa protoc-gen-buffa-packaging connectrpc-codegen"; exit 1 ;;
  esac
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$bin"
  # Each release's checksum file is pinned by digest; every binary is verified against it.
  fetch() { # repo tag checksums-sha256 binary...
    local repo=$1 tag=$2 sums=$3; shift 3
    local base="https://github.com/$repo/releases/download/$tag"
    curl -fsSL -o "$tmp/sums" "$base/checksums-sha256.txt"
    echo "$sums  $tmp/sums" | sha256sum -c --quiet -
    for name in "$@"; do
      curl -fsSL -o "$tmp/$name-$tag-$platform" "$base/$name-$tag-$platform"
      (cd "$tmp" && grep " $name-$tag-$platform\$" sums | sha256sum -c --quiet -)
      install -m 0755 "$tmp/$name-$tag-$platform" "$bin/$name"
    done
  }
  fetch anthropics/buffa "v{{BUFFA_VERSION}}" \
    1778f77c5cd175e6138ae81c48beba2e917cc61d77d8cb937cd9a81ba69a5a26 \
    protoc-gen-buffa protoc-gen-buffa-packaging
  fetch connectrpc/connect-rust "v{{CONNECT_RUST_VERSION}}" \
    b2ee4c7e446121918c9041bc6c515ecba6aa50c4787aa6368a72856719eb9c65 \
    protoc-gen-connect-rust
  echo "$want" > "$stamp"
  echo "Installed protoc plugins into $bin ($want)"

# Regenerate the committed Rust (crates/proto/src/gen) and TypeScript (app/lib/proto) code
gen-proto: proto-tools
  cd {{ROOT}} && bun run gen:proto

# Fail if the committed generated code drifts from proto/ (generates into a temp dir)
check-proto-gen: proto-tools
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  out=$(mktemp -d)
  trap 'rm -rf "$out"' EXIT
  PATH="$PWD/node_modules/.bin:$PATH" buf generate --output "$out"
  for dir in crates/proto/src/gen app/lib/proto; do
    diff -ru "$dir" "$out/$dir" || {
      echo "$dir is out of date. Run: just src gen"
      exit 1
    }
  done

# Lint and format-check proto/, and reject breaking changes against a git ref (default: main)
proto-check against="main":
  #!/usr/bin/env bash
  set -euo pipefail
  cd "{{ROOT}}"
  bunx buf lint
  bunx buf format --diff --exit-code
  if sha=$(git rev-parse --verify --quiet "{{against}}^{commit}") \
    && git ls-tree -r --name-only "$sha" -- proto | grep -q '\.proto$'; then
    bunx buf breaking --against ".git#ref=$sha"
  else
    echo "No proto/ at {{against}}; skipping breaking-change check"
  fi

# Format proto/ in place
fmt-proto:
  cd {{ROOT}} && bunx buf format --write
