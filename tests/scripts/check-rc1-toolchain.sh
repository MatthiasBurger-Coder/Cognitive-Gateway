#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  --help|-h) echo "Usage: bash tests/scripts/check-rc1-toolchain.sh stable"; exit 0 ;;
  stable) ;;
  *) exit 2 ;;
esac

git rev-parse HEAD
sha256sum Cargo.lock
uname -a
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
  rustup toolchain install stable --profile minimal --component clippy
fi
export RUSTUP_TOOLCHAIN=stable
rustc -Vv
cargo -V
cargo check --locked --workspace --all-targets
cargo build --locked --workspace
cargo test --locked -p gateway-domain --lib --test semantic_task_v1
cargo clippy --locked --workspace --all-targets -- -D warnings
