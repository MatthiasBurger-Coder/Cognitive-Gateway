#!/usr/bin/env bash
# Operator checks on WSL or native Linux with a local Docker Engine.
set -euo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")/../.."
[[ $(uname -s) == Linux && $(pwd -P) == "${CG_HOST_ROOT:?Set CG_HOST_ROOT}" ]] || exit 2
engine=$(docker info --format '{{.OSType}} {{.OperatingSystem}}')
[[ $engine == linux\ * && $engine != *"Docker Desktop"* ]] || exit 2
compose=(docker compose --env-file /dev/null -p "${CG_DESKTOP_ID:?Set CG_DESKTOP_ID}" -f compose.desktop.yaml)
session=$(cat /proc/sys/kernel/random/uuid)
# Use the container's JSON encoder so checkout paths stay data.
cwd=$("${compose[@]}" exec -T hooks python3 -Ic 'import json,sys; print(json.dumps(sys.argv[1]))' "$CG_HOST_ROOT")

# Linux exposes uptime in hundredths of a second, independent of clock corrections.
uptime_ms() {
    local seconds hundredths idle
    IFS='. ' read -r seconds hundredths idle < /proc/uptime
    printf '%d' "$((10#$seconds * 1000 + 10#$hundredths * 10))"
}

check_decision() {
    local event=$1 turn=$2 expected=$3 prompt=${4:-} budget=5 status=0
    local start deadline response elapsed
    if [[ $event == UserPromptSubmit ]]; then budget=25; fi
    start=$(uptime_ms)
    deadline=$(($(date +%s) + budget - 1))
    response=$(printf '{"hook_event_name":"%s","session_id":"%s","turn_id":"%s","cwd":%s,"prompt":"%s"}' \
        "$event" "$session" "$turn" "$cwd" "$prompt" |
        timeout -k 1 "$budget" "${compose[@]}" exec -T hooks timeout -k 1 "$((budget - 1))" \
            python3 -IB /opt/desktop/entry.py hook "$event" "$deadline") || status=$?
    elapsed=$(($(uptime_ms) - start))
    printf '%s turn=%s status=%d elapsed_ms=%d\n' "$event" "$turn" "$status" "$elapsed"
    ((status == expected && elapsed >= 0 && elapsed < budget * 1000))
    if [[ $event == UserPromptSubmit && $turn == explicit ]]; then
        [[ $response == *'"additionalContext": "CG inspection approved'* ]]
    fi
}

check_decision PreToolUse missing 2
check_decision UserPromptSubmit ordinary 0 Hello
check_decision PreToolUse ordinary 0
check_decision UserPromptSubmit explicit 0 'CG: inspect workspace dependencies'
check_decision PreToolUse explicit 2
check_decision PreToolUse ordinary 2
check_decision UserPromptSubmit denied 2 'CG: unsupported'
check_decision PreToolUse denied 2
check_decision UserPromptSubmit denied 2 Hello

# Each run gets a fresh private home, catalog and admission.
for client in codex pi; do
    "${compose[@]}" run --rm -T --no-deps --entrypoint python3 verify \
        -IB tests/desktop/check_mcp.py "$client"
done

pi_status=0
listing=$("${compose[@]}" run --rm -T pi pi mcp list) || pi_status=$?
printf 'pi_status=%d\n' "$pi_status"
((pi_status == 0))
grep -q '^cognitive_gateway: connected' <<<"$listing"
if grep -q '^cognitive_gateway_prod:' <<<"$listing"; then
    exit 1
fi
"${compose[@]}" run --rm -T --no-deps verify verify plan python:architecture test_dependencies
"${compose[@]}" run --rm -T --no-deps verify verify run python:architecture test_dependencies
