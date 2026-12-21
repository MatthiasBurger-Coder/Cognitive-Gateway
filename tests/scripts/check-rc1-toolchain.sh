#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  --help|-h) echo "Usage: bash tests/scripts/check-rc1-toolchain.sh msrv|stable"; exit 0 ;;
  msrv|stable) ;;
  *) exit 2 ;;
esac

minimum=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["rust-version"])')
version="$minimum"
if [[ "$1" == stable ]]; then version=stable; fi

git rev-parse HEAD
sha256sum Cargo.lock
uname -a
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
  rustup toolchain install "$version" --profile minimal --component clippy
fi
export RUSTUP_TOOLCHAIN="$version"
rustc -Vv
cargo -V
actual=$(rustc -V | cut -d' ' -f2)
if [[ "$actual" != "$minimum" ]]; then
  echo "Rust $1 resolved to $actual but Cargo.toml declares $minimum. Align the workspace with latest stable." >&2
  exit 1
fi
cargo check --locked --workspace --all-targets
cargo build --locked --workspace
cargo test --locked -p gateway-domain --lib --test semantic_task_v1
cargo clippy --locked --workspace --all-targets -- -D warnings
