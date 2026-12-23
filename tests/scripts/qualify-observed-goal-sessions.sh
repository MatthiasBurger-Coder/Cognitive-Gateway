#!/usr/bin/env bash
# Requires the real PostgreSQL host supplied by the common qualification runner.
set -euo pipefail

# Purpose: Qualify observed-goal sessions with PostgreSQL; retain coverage evidence.
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
  cat <<'HELP'
Usage: tests/scripts/qualify-observed-goal-sessions.sh EVIDENCE_DIR

Qualify observed-goal sessions with PostgreSQL; retain coverage evidence.
Requires Bash, Python 3 and cargo-llvm-cov. Resets coverage build state; builds/runs tests.
Writes reports into EVIDENCE_DIR; reuse may overwrite existing evidence.
Run via tests/scripts/cognitive-test-host.py to supply CG_COGNITIVE_TEST_DATABASE.
Exit 0: checks passed/help; nonzero: setup/check failure; 2: usage error.
HELP
  exit 0
fi
if [[ $# != 1 || -z "${1:-}" || "${1:-}" == -* ]]; then
  echo 'Invalid test runner arguments; see --help.' >&2
  exit 2
fi
cd "$(dirname "$0")/../.."
: "${CG_COGNITIVE_TEST_DATABASE:?Use tests/scripts/cognitive-test-host.py to supply PostgreSQL}"
output="${1:?Supply an evidence directory}"
mkdir -p "$output"
output="$(cd "$output" && pwd -P)"
# Keep instrumented tests and native CLI consumers in one optimized profile.
export CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=1
export CARGO_LLVM_COV_TARGET_DIR="${CARGO_LLVM_COV_TARGET_DIR:-$PWD/target/observed-goal-coverage}"
source tests/scripts/with-coverage-env.sh
export CARGO_TARGET_DIR="$CARGO_LLVM_COV_TARGET_DIR"
cargo llvm-cov clean --workspace
coverage_env="$(cargo llvm-cov show-env --sh)"
eval "$coverage_env"
export CG_QUALIFICATION_BIN_DIR="$CARGO_TARGET_DIR/debug"
cargo test -p gateway-application -p gateway-daemon --all-targets --locked --no-run
cargo test -p gateway-application -p gateway-daemon --all-targets --locked -- --test-threads=1
cargo test -p gateway-daemon --lib --locked natural_language::transport::qualification::offline_text_session_round_trip -- --ignored --exact
cargo llvm-cov report --json --output-path "$output/coverage.json"
python3 tests/scripts/check-observed-goal-coverage.py --self-test
python3 tests/scripts/check-observed-goal-coverage.py "$output/coverage.json" > "$output/coverage-counts.txt"
