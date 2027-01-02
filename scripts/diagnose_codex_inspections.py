"""Operator-only inspection set diagnostics. No dispatch or grant installation."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def diagnose(hook, options, route, directory, report):
    """Caller holds the private diagnostic directory lock."""
    key = digest([str(hook["ROOT"]), options["--project"], options["--workspace"],
                  options["--binding"], options["--principal"], route.capability])
    state = directory / ("inspection-" + key + ".json")
    warned = []
    if state.is_symlink() or state.exists():
        hook["private_inspection"](state)
        if state.stat().st_size > 8192:
            raise ValueError("invalid diagnostics")
        warned = json.loads(state.read_bytes())
        if not isinstance(warned, list) or not all(isinstance(item, str) for item in warned):
            raise ValueError("invalid diagnostics")
    try:
        hook["inspection_profile"](options, route)
    except hook["Blocked"] as denial:
        # Only the bounded profile diagnostic can reach this sink. No child stderr.
        message = str(denial)
        reason = digest(message)
        if reason not in warned:
            with tempfile.NamedTemporaryFile(dir=directory, delete=False) as tmp:
                try:
                    tmp.write(json.dumps([*warned, reason]).encode())
                    tmp.flush()
                    os.fsync(tmp.fileno())
                    os.replace(tmp.name, state)
                finally:
                    Path(tmp.name).unlink(missing_ok=True)
            report(message)
        return 2
    if warned:
        state.unlink()
        project = json.dumps(options["--project"][:80])
        report(f"CG project {project} {route.capability} inspection set verified again.")
    return 0


def main():
    hook = runpy.run_path(str(Path(__file__).with_name("codex_gateway_hook.py")))
    renewal = runpy.run_path(str(Path(__file__).with_name("profile_renewal.py")))
    routes = {route.capability: route for route in hook["ROUTES"].values()}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capability", choices=routes)
    parser.add_argument("--diagnostics", type=Path, required=True)
    args = parser.parse_args()
    try:
        _, _, options = hook["launcher"]()
        with renewal["locked"](args.diagnostics):
            return diagnose(hook, options, routes[args.capability], args.diagnostics, print)
    except hook["OPTIONAL_ERRORS"]:
        print("CG inspection diagnostics unavailable. Check launcher and private storage.",
              file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
