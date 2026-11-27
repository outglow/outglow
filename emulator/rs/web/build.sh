#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
target="${CARGO_TARGET_DIR:-$here/target}"
out="$here/pkg"
cargo build --manifest-path "$here/Cargo.toml" --release --target wasm32-unknown-unknown --lib
mkdir -p "$out"
wasm="$target/wasm32-unknown-unknown/release/webemu.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -O3 "$wasm" -o "$out/webemu.wasm"
else
  cp "$wasm" "$out/webemu.wasm"
fi
ls -l "$out/webemu.wasm"
