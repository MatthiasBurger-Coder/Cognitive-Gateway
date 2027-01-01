#!/usr/bin/env python3
"""CG_485_STATUS_BIN adapter exclusively for the disposable capture/replay fixture."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import dashboard


def main():
    if not os.environ.get("CG_COGNITIVE_TEST_DATABASE"):
        raise SystemExit("Disposable test database required")
    verifier = Path(os.environ["CG_EDIT_BIN"]) / "cg-verify-development"
    result = subprocess.run([verifier, *sys.argv[1:]], capture_output=True, check=True, timeout=6)
    if sys.argv[1] == "--explain":
        expected = json.loads(result.stdout)
        profile = Path(sys.argv[2])
        cfg = dashboard.read_private(profile)
        record = dashboard.read_private(Path(cfg["decision_record"]))
        grants = dashboard.read_private(Path(cfg["decision_grants"]))
        selected = {k: record[k] for k in ("receipt", "decision", "task")}
        selected["turn"] = dashboard.digest(record["receipt"])
        allowed = set(grants["references"]) | {selected["turn"], selected["decision"]}
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for name in ("decision.json", "status.json"):
                with (directory / name).open("xb") as out:
                    os.fchmod(out.fileno(), 0o600)
                    out.write(profile.read_bytes())
            scope = dashboard.digest(cfg["workspace"])
            actual = dashboard.decision(directory, verifier, selected, allowed, scope)
            assert actual["lookup"] == expected["lookup"] == "hit"
            assert len(actual["contributions"]) == expected["presented"] == 2
            for key in ("recommendation", "stage", "influence", "source", "revision"):
                assert [c[key] for c in actual["contributions"]] == [c[key] for c in expected["contributions"]]
            assert dashboard.capture_status(directory, verifier, scope)["status"] in ("unknown", "capture_stalled")
            assert "private" not in json.dumps(actual)
    sys.stdout.buffer.write(result.stdout)


if __name__ == "__main__":
    main()
