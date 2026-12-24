"""Plan or run an authorized development check with governed recall."""

import json
import subprocess
import sys

import codex_gateway_hook as gateway


def main(args, *, report_stage=None):
    try:
        if report_stage:
            report_stage("plan")
        if len(args) == 2 and args[0] in ("plan-file", "run-file"):
            plan = gateway.plan_for_file(args[1])
            action = args[0].removesuffix("-file")
            extra = []
        elif (len(args) == 3 and args[0] in ("plan", "run")) or (
            len(args) == 5 and args[0] == "run" and args[3] == "--for"
        ):
            action, package, suite, *extra = args
            plan = gateway.verification_plan(package, suite)
        else:
            print(
                "usage: python3 scripts/codex_verify.py plan|run PACKAGE SUITE [--for FILE] or plan-file|run-file FILE",
                file=sys.stderr,
            )
            return 2
        print(json.dumps(plan), flush=True)
        if action == "plan":
            return 0
        # A declared relationship never selects an executable check by itself.
        if args[0] == "run-file" and plan.get("association") != "executed":
            print(
                "No unique observed test for this file. Select an authorized suite.",
                file=sys.stderr,
            )
            return 2
        if args[0] == "run-file":
            extra = ["--observed", args[1], plan["association_source"]]
        cmd = gateway.verification_command("run", *plan["target"], *extra)
        if report_stage:
            report_stage("test")
            # Arbitrary test diagnostics must not enter deployment logs.
            return subprocess.run(cmd, cwd=gateway.ROOT, stderr=subprocess.DEVNULL,
                                  check=False).returncode
        return subprocess.run(cmd, cwd=gateway.ROOT, check=False).returncode
    except (gateway.Blocked, OSError, ValueError, KeyError, subprocess.SubprocessError):
        print(
            "CG verification unavailable. Check the installed profile, database and verification target.",
            file=sys.stderr,
        )
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
