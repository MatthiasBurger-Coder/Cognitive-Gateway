#!/usr/bin/env bash
# Use the existing reviewed desktop client image, with no services or credentials.
set -euo pipefail
if (( $# )); then
    if [[ $# == 1 && ( $1 == --help || $1 == -h ) ]]; then
        echo 'Usage: probe-activation-compose.sh'
        echo 'Run the installed client activation probe in a reviewed local image.'
        exit 0
    fi
    echo 'Usage: probe-activation-compose.sh' >&2
    exit 2
fi
cd "$(dirname "$0")/../.."
export ACT_ROOT="$PWD"
: "${CG_ACTIVATION_IMAGE:?set a reviewed desktop image ID}"
: "${CG_CODEX_CLI:?set the pinned native Linux executable}"
: "${CG_EDIT_BIN:?set the directory of cg-edit}"
[[ "$CG_ACTIVATION_IMAGE" =~ ^sha256:[a-f0-9]{64}$ ]]
project="cg-activation-$(cat /proc/sys/kernel/random/uuid)"
docker compose --env-file /dev/null -p "$project" -f - run --rm --no-deps -T probe <<'YAML'
services:
  probe:
    image: ${CG_ACTIVATION_IMAGE}
    pull_policy: never
    network_mode: none
    read_only: true
    tmpfs: ["/tmp:mode=1777"]
    environment:
      HOME: /tmp
      CG_EDIT_BIN: /opt
      CG_CODEX_CLI: /opt/codex
    volumes:
      - ${ACT_ROOT}/scripts/client_activation.py:/probe/scripts/client_activation.py:ro
      - ${ACT_ROOT}/scripts/activation_hook.py:/probe/scripts/activation_hook.py:ro
      - ${ACT_ROOT}/tests/scripts/test_client_activation.py:/probe/tests/scripts/test_client_activation.py:ro
      - ${ACT_ROOT}/.codex/hooks.json:/probe/.codex/hooks.json:ro
      - ${CG_EDIT_BIN}/cg-edit:/opt/cg-edit:ro
      - ${CG_CODEX_CLI}:/opt/codex:ro
    entrypoint: ["python3", "-IB", "/probe/tests/scripts/test_client_activation.py", "-v"]
YAML
