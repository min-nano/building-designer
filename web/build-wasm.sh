#!/bin/sh
# Rust を wasm にし、呼び出し用の JavaScript を web/src/gen に作る。
# wasm-bindgen の版は Cargo.toml の wasm-bindgen と同じにする。
set -eu
cd "$(dirname "$0")/.."
cargo build --release --target wasm32-unknown-unknown -p bd-wasm -p bd-wasm-report
for name in wasm wasm_report; do
  wasm-bindgen --target web --out-dir web/src/gen --out-name "$name" \
    "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/bd_$name.wasm"
done
