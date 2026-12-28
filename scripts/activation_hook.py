"""Installed activation probe. Real submissions require the independent turn host."""
import json
import http.client
import os
from pathlib import Path
import re
import subprocess
import sys


def main():
    event = json.loads(sys.stdin.buffer.read(65537))
    name = event["hook_event_name"]
    if name not in ("UserPromptSubmit", "PreToolUse"):
        raise ValueError
    if os.environ.get("CG_ACTIVATION_PROBE") == "1" and set(event) == {"hook_event_name"}:
        print(json.dumps({"observed": name}))
        return
    # Only the trusted host knows the turn's loopback endpoint. No redirects,
    # environment proxy or workspace executable participates in dispatch.
    port, token = os.environ["CG_TURN_GATE"].split("/")
    host = http.client.HTTPConnection("127.0.0.1", int(port), timeout=5)
    try:
        body = {"event": name, "prompt": event.get("prompt") if name == "UserPromptSubmit" else None}
        host.request("POST", "/" + token + "/hook", json.dumps(body).encode())
        reply = host.getresponse()
        if reply.status != 200:
            raise ValueError
        print(json.dumps(json.loads(reply.read(32768))))
    finally:
        host.close()


if __name__ == "__main__":
    try:
        # Only the managed host supplies this ephemeral correlation token.
        # Persist the child's observed exit status, never its input or output.
        key = os.environ.get("CG_TURN_RESULT")
        if key and len(sys.argv) == 1:
            if not re.fullmatch("[a-f0-9]{64}", key):
                raise ValueError
            child = subprocess.run([sys.executable, "-IB", __file__, "--dispatch"], timeout=5.5)
            with Path("exit-" + key).open("x", encoding="ascii") as output:
                output.write(str(child.returncode))
            sys.exit(child.returncode)
        main()
    except Exception:
        print("CG launcher failed before dispatch. Check the managed turn host.", file=sys.stderr)
        sys.exit(2)
