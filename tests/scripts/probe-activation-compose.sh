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
: "${CG_EDIT_BIN:?set the directory of cg-edit}"
export CG_ACTIVATION_CLIENT="${CG_ACTIVATION_CLIENT:-codex}"
client_mount=()
case "$CG_ACTIVATION_CLIENT" in
    codex) client_mount=(-v "${CG_CODEX_CLI:?set the pinned native Linux executable}:/opt/codex:ro") ;;
    pi) ;; # Use the Pi bundle and Node installation in the reviewed image.
    *) exit 2 ;;
esac
[[ "$CG_ACTIVATION_IMAGE" =~ ^sha256:[a-f0-9]{64}$ ]]
export CG_ACTIVATION_SUITE="${CG_ACTIVATION_SUITE:-test_client_activation.py}"
case "$CG_ACTIVATION_SUITE" in
    test_client_activation.py) ;;
    test_turn_supervisor.py) client_mount+=(-v "$CG_EDIT_BIN/cg-turn:/opt/cg-turn:ro") ;;
    *) exit 2 ;;
esac
project="cg-activation-$(cat /proc/sys/kernel/random/uuid)"
docker compose --env-file /dev/null -p "$project" -f - run --rm --no-deps -T "${client_mount[@]}" probe <<'YAML'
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
      CG_ACTIVATION_CLIENT: ${CG_ACTIVATION_CLIENT}
      CG_NODE: /usr/local/bin/node
      CG_PI_CLI: /usr/local/lib/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js
    volumes:
      - ${ACT_ROOT}/scripts/client_activation.py:/probe/scripts/client_activation.py:ro
      - ${ACT_ROOT}/scripts/project_snapshot.py:/probe/scripts/project_snapshot.py:ro
      - ${ACT_ROOT}/scripts/workspace_discovery.py:/probe/scripts/workspace_discovery.py:ro
      - ${ACT_ROOT}/scripts/local_admission.py:/probe/scripts/local_admission.py:ro
      - ${ACT_ROOT}/scripts/activation_hook.py:/probe/scripts/activation_hook.py:ro
      - ${ACT_ROOT}/scripts/activation_pi.ts:/probe/scripts/activation_pi.ts:ro
      - ${ACT_ROOT}/scripts/turn_supervisor.py:/probe/scripts/turn_supervisor.py:ro
      - ${ACT_ROOT}/scripts/codex_gateway_hook.py:/probe/scripts/codex_gateway_hook.py:ro
      - ${ACT_ROOT}/tests/scripts/test_turn_supervisor.py:/probe/tests/scripts/test_turn_supervisor.py:ro
      - ${ACT_ROOT}/tests/scripts/test_client_activation.py:/probe/tests/scripts/test_client_activation.py:ro
      - ${ACT_ROOT}/.codex/hooks.json:/probe/.codex/hooks.json:ro
      - ${CG_EDIT_BIN}/cg-edit:/opt/cg-edit:ro
    entrypoint: ["python3", "-IB", "/probe/tests/scripts/${CG_ACTIVATION_SUITE}", "-v"]
YAML
