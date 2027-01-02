#!/usr/bin/env python3
"""CG_485_STATUS_BIN adapter exclusively for the disposable capture/replay fixture."""
from contextlib import closing
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import dashboard


def check_refresh(directory, verifier, scope, selected, allowed, expected):
    """Compare HTTP with the installed operator and withdraw only fixture grants."""
    def write(name, value):
        with (directory / name).open("w") as out:
            os.fchmod(out.fileno(), 0o600)
            json.dump(value, out)

    path = "/v1/snapshot/" + scope
    revision = dashboard.digest("fixture", scope)
    now = int(time.time())
    access = dict(scope=scope, revision=revision, expires=now + 120,
                  views=["decisions"], references=sorted(allowed))
    write("snapshot.json", dict(scope=scope, revision=revision, at=now, selected=selected))
    write("access.json", access)
    with dashboard.serve([directory], verifier=verifier) as server:
        def get(target, status):
            with closing(HTTPConnection(*server.server_address, timeout=6)) as client:
                client.request("GET", target, headers={"Authorization": "Bearer " + server.token})
                response = client.getresponse()
                assert response.status == status
                assert response.getheader("Cache-Control") == "no-store"
                return json.loads(response.read())

        worker = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": .03})
        worker.start()
        try:
            actual = get(path, 200)["decisions"]
            assert actual == expected
            assert sorted(c["influence"] for c in actual["contributions"]) == ["applied", "unknown"]
            # A second presentation must not inflate the two recommendations.
            assert len({c["recommendation"] for c in actual["contributions"]}) == 2
            evidence = next(c["change"] for c in actual["contributions"] if "change" in c)
            access["references"].remove(evidence)
            write("access.json", access)
            refreshed = get(path, 200)
            assert evidence not in json.dumps(refreshed)
            rows = refreshed["decisions"]["contributions"]
            assert len(rows) == 2 and all(c["influence"] == "unknown" for c in rows)
            access["references"].remove(selected["decision"])
            write("access.json", access)
            withheld = get(path, 200)
            assert withheld["unavailable"] == ["decisions"] and "decisions" not in withheld
            assert selected["decision"] not in json.dumps(withheld)
            assert get(path + "/" + selected["decision"], 403) == {"error": "denied"}
            if os.environ.get("CG_DASHBOARD_BROWSER") == "1":
                access["references"] = sorted(allowed)
                write("access.json", access)
                write("expected.json", expected)
                params = dict(port=server.server_port, token=server.token, home=str(directory))
                subprocess.run(["node", str(Path(__file__).with_name("dashboard_browser.mjs")), "--decision"],
                               env={"PATH": os.environ["PATH"], "HOME": str(directory)},
                               input=json.dumps(params), text=True, timeout=40, check=True)
        finally:
            server.shutdown()
            worker.join()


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
        scope = dashboard.digest(cfg["workspace"])
        selected["turn"] = dashboard.digest(scope, cfg["assignment"]["owner"]["client_owner"], record["receipt"])
        allowed = set(grants["references"]) | {selected["turn"], selected["decision"]}
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for name in ("decision.json", "status.json"):
                with (directory / name).open("xb") as out:
                    os.fchmod(out.fileno(), 0o600)
                    out.write(profile.read_bytes())
            actual = dashboard.decision(directory, verifier, selected, allowed, scope)
            assert actual["lookup"] == expected["lookup"] == "hit"
            assert len(actual["contributions"]) == expected["presented"] == 2
            for key in ("recommendation", "stage", "influence", "source", "revision"):
                assert [c[key] for c in actual["contributions"]] == [c[key] for c in expected["contributions"]]
            assert dashboard.capture_status(directory, verifier, scope)["status"] in ("unknown", "capture_stalled")
            assert "private" not in json.dumps(actual)
            check_refresh(directory, verifier, scope, selected, allowed, actual)
    sys.stdout.buffer.write(result.stdout)


if __name__ == "__main__":
    main()
