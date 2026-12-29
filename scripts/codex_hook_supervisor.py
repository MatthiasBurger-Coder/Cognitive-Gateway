"""Run outside the dispatcher, even when it fails to parse. No sink or state."""

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
import time

DISPATCHER = Path("scripts/codex_gateway_hook.py")
LIMITS = {"UserPromptSubmit": 23, "PreToolUse": 3}
MAX_REPLY = 1024 * 1024


def fail(reason, status="unknown"):
    # Private channel to the shell. Never print child output on error.
    print(f"stage=dispatch reason={reason} exit={status}")
    return 2


def supervise(event):
    deadline = time.monotonic() + LIMITS[event]
    if not DISPATCHER.is_file():
        return fail("missing_dispatcher")
    windows = sys.platform == "win32"
    command = [sys.executable, "-I", "-S"] if windows else ["python3", "-I"]
    try:
        child = subprocess.Popen(
            [*command, DISPATCHER], stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, start_new_session=not windows,
        )
    except OSError:
        return fail("spawn")

    # A descendant retaining stdout must not keep the hook alive (also on
    # Windows, where communicate() can block draining pipes after kill).
    replies = []

    def drain():
        with child.stdout:
            replies.append(child.stdout.read(MAX_REPLY + 1))

    reader = threading.Thread(target=drain, daemon=True)
    reader.start()
    try:
        status = child.wait(timeout=max(0, deadline - time.monotonic()))
    except subprocess.TimeoutExpired:
        status = None
    reader.join(max(0, deadline - time.monotonic()))
    if status is None or reader.is_alive():
        try:
            if windows:
                child.kill()
            else:
                os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=0.25)
        except (OSError, subprocess.TimeoutExpired):
            pass
        return fail("timeout", status if status is not None and status >= 0 else "unknown")
    if status < 0:
        return fail("signal")
    if status:
        if status == 1:
            try:
                compile(DISPATCHER.read_bytes(), str(DISPATCHER), "exec")
            except SyntaxError:
                return fail("syntax", status)
            except OSError:
                pass
        return fail("exit", status)
    if not replies or len(replies[0]) > MAX_REPLY:
        return fail("invalid_reply", status)
    if replies[0]:
        try:
            reply = json.loads(replies[0])
            if not isinstance(reply, dict):
                return fail("invalid_reply", status)
        except (ValueError, RecursionError):
            return fail("invalid_reply", status)
        print(json.dumps(reply))
    return 0


if __name__ == "__main__":
    sys.exit(supervise(sys.argv[1]))
