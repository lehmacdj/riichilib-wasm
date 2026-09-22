#!/usr/bin/env bash
set -euo pipefail

demo_dir="$(cd -- "$(dirname -- "$0")" && pwd)"
repo_dir="$(cd -- "$demo_dir/../../.." && pwd)"
# A rustup toolchain >=1.88 is required by existing let-chain syntax.
if command -v rustup >/dev/null 2>&1; then
  export RUSTC="$(rustup which rustc)"
  export RUSTDOC="$(rustup which rustdoc)"
  export CARGO="$(rustup which cargo)"
  export PATH="$(dirname -- "$CARGO"):$PATH"
fi
wasm-pack build "$repo_dir/libriichi-wasm" --target web \
  --out-dir examples/web-demo/ev-pkg --release
