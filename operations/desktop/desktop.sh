#!/usr/bin/env bash
# Linux operator transport. All authorization decisions run in the hooks container.
set -euo pipefail
umask 077
action=${1:-}
if [[ $action == --help || $action == -h ]]; then
    echo 'Usage: bash operations/desktop/desktop.sh profile hooks|mcp | verify ARGS... | hook ID SOCKET EVENT'
    exit 0
fi
shift || exit 2
if [[ $action == hook ]]; then
    # Codex blocks on exit 2. A CLI failure or a missing receipt must also block.
    trap 'echo "Gateway hook unavailable or denied." >&2; exit 2' EXIT
    id=$1 socket=$2 event=$3
    [[ $id =~ ^[a-z][a-z0-9-]{1,39}$ && $socket == unix:///* ]]
    case $event in
        UserPromptSubmit) limit=23 ;;
        PreToolUse) limit=4 ;;
        *) exit 2 ;;
    esac
    deadline=$(($(date +%s) + limit))
    log=$(mktemp)
    trap 'rm -f -- "$log"; echo "Gateway hook unavailable or denied." >&2; exit 2' EXIT
    result=$(timeout -k .3 "$limit" docker --host "$socket" exec -i "$id-hooks-1" \
        timeout -k .2 "$limit" python3 -IBu /opt/desktop/entry.py hook "$event" "$deadline" 2>"$log")
    # Docker multiplexes stdout and stderr independently. Their arrival order
    # cannot identify the last record. Only stderr carries the receipt.
    receipt=$(<"$log")
    pattern='^\{"stage": "hook", "elapsed_ms": [0-9]+, "status": 0\}$'
    [[ $receipt =~ $pattern ]]
    if [[ -n $result ]]; then
        [[ $event == UserPromptSubmit && $result != *$'\n'* && $result == '{"hookSpecificOutput": '*'}' ]]
        printf '%s\n' "$result"
    fi
    rm -f -- "$log"
    trap - EXIT
    exit 0
fi

cd "$(dirname -- "${BASH_SOURCE[0]}")/../.."
[[ $(pwd -P) == "${CG_HOST_ROOT:?}" && ${CG_DESKTOP_ID:?} =~ ^[a-z][a-z0-9-]{1,39}$ ]] || exit 2
id=$CG_DESKTOP_ID
case $action in
    profile)
        socket=${DOCKER_HOST:-$(docker context inspect --format '{{.Endpoints.docker.Host}}')}
        [[ $socket == unix:///* ]] || exit 2
        # Use the image's encoders. No host Python or interpolation into JSON.
        docker --host "$socket" exec -i "$id-hooks-1" python3 -IB - \
            "$CG_HOST_ROOT" "$id" "$socket" "$1" <<'PY'
import json, os, shlex, sys
root, project, socket, kind = sys.argv[1:]
if root != os.environ["CG_HOST_ROOT"] or project != os.environ["CG_WORKSPACE"]:
    sys.exit(2)
if kind == "hooks":
    launch = ["bash", root + "/operations/desktop/desktop.sh", "hook", project, socket]
    print(json.dumps({"hooks": {
        event: [{"hooks": [{"type": "command", "command": shlex.join(launch + [event]),
                            "timeout": budget}]}]
        for event, budget in [("UserPromptSubmit", 25), ("PreToolUse", 5)]
    }}, indent=2))
elif kind == "mcp":
    print('[mcp_servers.cognitive_gateway]')
    print('command = "docker"')
    print("args =", json.dumps(["--host", socket, "exec", "-i", project + "-codex-1",
                                "python3", "-IB", "/opt/desktop/entry.py", "mcp"], ensure_ascii=False))
    print('env_vars = []')
    print('startup_timeout_sec = 10')
    print('tool_timeout_sec = 35')
    sys.path.insert(0, "/opt/desktop")
    from entry import desktop_tools
    print("enabled_tools =", json.dumps(desktop_tools()))
else:
    sys.exit(2)
PY
        ;;
    verify)
        read -r start _ < /proc/uptime
        log=$(mktemp)
        trap 'rm -f -- "$log"' EXIT
        status=0
        docker compose --env-file /dev/null -p "$id" -f compose.desktop.yaml \
            run --rm -T --no-deps verify verify "$@" 2>"$log" || status=$?
        pattern='^\{"stage": "(admission|database|plan|test)", "elapsed_ms": [0-9]+, "status": ([012])\}$'
        mapfile -t records < <(grep -E '^\{"stage"' "$log" || true)
        if (( ${#records[@]} == 1 )) && [[ ${records[0]} =~ $pattern ]] &&
            [[ ${BASH_REMATCH[2]} == "$status" ]] &&
            [[ $status == 2 || ${BASH_REMATCH[1]} == test || ( $status == 0 && ${BASH_REMATCH[1]} == plan ) ]]; then
            printf '%s\n' "${records[0]}" >&2
            exit "$status"
        fi
        read -r end _ < /proc/uptime
        printf '{"stage":"startup","elapsed_ms":%d,"status":2,"transport_status":%d}\n' \
            "$(( (10#${end/./} - 10#${start/./}) * 10 ))" "$status" >&2
        exit 2
        ;;
    *) exit 2 ;;
esac
