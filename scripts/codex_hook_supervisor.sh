# Called by the Git alias at the worktree root. Keep interpreter errors private.
case "$1" in
    UserPromptSubmit|PreToolUse) event=$1 ;;
    *) exit 2 ;;
esac
fail() {
    printf 'cg_hook_v1 event=%s %s correlation=unavailable evidence=incomplete\n' "$event" "$1" >&2
    exit 2
}
case "$(uname)" in
    MINGW*) set -- py.exe -3 -I -S ;;
    *) set -- python3 -I ;;
esac
command -v "$1" >/dev/null 2>&1 || fail 'stage=bootstrap reason=missing_interpreter exit=unknown'
# Buffer until success. A traceback, launcher error or partial reply must never
# reach the host. The supervisor returns a fixed vocabulary on failure.
reply=$("$@" scripts/codex_hook_supervisor.py "$event" 2>/dev/null)
status=$?
if [ "$status" = 0 ]; then
    if [ -n "$reply" ]; then printf '%s\n' "$reply"; fi
    exit 0
fi
if [ "$status" = 2 ] && [ "${#reply}" -le 80 ] &&
   [ "$(printf '%s\n' "$reply" | grep -Ex 'stage=dispatch reason=(syntax|missing_dispatcher|spawn|timeout|exit|signal|invalid_reply) exit=(unknown|[0-9]{1,10})')" = "$reply" ] &&
   [ -n "$reply" ]; then
    fail "$reply"
fi
fail "stage=bootstrap reason=supervisor_failed exit=$status"
