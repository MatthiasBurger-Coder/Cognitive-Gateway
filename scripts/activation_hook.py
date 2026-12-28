"""Installed activation probe. Real submissions require the independent turn host."""
import json
import os
import sys


def main():
    event = json.loads(sys.stdin.buffer.read(65537))
    name = event["hook_event_name"]
    if name not in ("UserPromptSubmit", "PreToolUse"):
        raise ValueError
    if os.environ.get("CG_ACTIVATION_PROBE") == "1" and set(event) == {"hook_event_name"}:
        print(json.dumps({"observed": name}))
        return
    # Never answer an actual user request from a startup check.
    raise ValueError


if __name__ == "__main__":
    try:
        main()
    except Exception:
        print("CG launcher failed before dispatch. Check the managed turn host.", file=sys.stderr)
        sys.exit(2)
