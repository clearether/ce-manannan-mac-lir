#!/bin/bash
# Prepare the macOS Rust toolchain. Never change the system-wide xcode-select setting.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]] || { echo 'macOS が必要です。' >&2; exit 1; }

export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if ! command -v cargo >/dev/null && ! command -v rustup >/dev/null; then
  installer=$(mktemp)
  trap 'rm -f "$installer"' EXIT
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$installer"
  sh "$installer" -y --profile minimal --default-toolchain stable
fi
if command -v rustup >/dev/null; then
  rustup toolchain install stable --profile minimal --component clippy,rustfmt
fi
rustc --version
cargo --version
cargo fmt --version
cargo clippy --version
xcrun --sdk macosx --show-sdk-path
xcrun --find clang
cargo fetch --locked
if ! xcrun --sdk macosx metal --version >/dev/null 2>&1; then
  echo 'Metal コンパイラがないため、GPUI の runtime_shaders を使用します。'
fi
