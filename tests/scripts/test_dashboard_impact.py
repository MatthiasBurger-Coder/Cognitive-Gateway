"""Synthetic #633 observations through the authenticated dashboard entry point."""
from contextlib import closing
from copy import deepcopy
from http.client import HTTPConnection
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_dashboard import ROOT, events, learning_report, running, sample, write


def known_study(home):
    study = json.loads((home / "learning.json").read_text())
    study["at"] -= 7200
    first, second = study["tasks"][1:3]
    first.update(attempts=["1"*64, "1"*64, "2"*64], failure=100, repair=220,
                 observed_until=605020, recurrence=False, changed=True, input=0, output=0)
    second.update(failure=100, repair=340, observed_until=605139, recurrence=True)
    item = dict(recommendation="3"*64, presentation="4"*64,
                review=dict(independent=True, evidence="5"*64, disputed=False,
                            harmful=True, misleading=True, unnecessary=False))
    first["presentations"] = [item, item, dict(recommendation="6"*64, presentation="7"*64)]
    study["tasks"].append(first)
    for key, seconds, tokens in (("b", 100, 20), ("c", 110, 10),
                                 ("d", None, 15), ("e", 30, None), ("f", 10, 10)):
        pair = deepcopy(study["pairs"][0])
        pair["frozen_inputs"] = key * 64
        pair["assisted"].update(seconds=seconds, tokens=tokens)
        if key == "f":
            pair["control_exposed"] = True
        study["pairs"].append(pair)
    return study


class Impact(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.access, _ = sample(self.home, ROOT)
        self.access["views"] = ["impact"]
        self.study = known_study(self.home)
        self.server = self.enterContext(running([self.home]))

    def read(self):
        write(self.home / "learning.json", self.study)
        write(self.home / "access.json", dict(self.access, learning_digest=events.digest(self.study)))
        with closing(HTTPConnection(*self.server.server_address, timeout=3)) as client:
            client.request("GET", "/v1/snapshot/" + self.access["scope"],
                           headers={"Authorization": "Bearer " + self.server.token})
            response = client.getresponse()
            self.assertEqual(response.status, 200)
            return json.loads(response.read())

    def test_reconciles_report_and_only_complete_distinct_pairs(self):
        expected = learning_report.report(self.study, self.access["frozen"])
        actual = self.read()["impact"]
        for key in ("start", "days", "population", "missing", "excluded", "groups"):
            self.assertEqual(actual[key], expected[key])
        self.assertEqual(actual["at"], self.study["at"])
        self.assertEqual(actual["pairs"], [
            dict(client="codex", seconds=-10, tokens=13),
            dict(client="codex", seconds=0, tokens=0),
            dict(client="codex", seconds=10, tokens=-10),
        ])
        self.assertEqual(actual["unmatched"], 3)
        self.assertNotIn(self.study["pairs"][0]["assisted"]["run"], json.dumps(actual))

    def test_empty_and_missing_are_distinct_from_restricted(self):
        self.study.update(tasks=[], pairs=[])
        self.assertEqual(self.read()["impact"]["missing"], 5)
        self.study["manifest"]["cohort"] = []
        denied = self.read()
        self.assertIn("impact", denied["unavailable"])
        self.assertNotIn("impact", denied)
        self.access["frozen"] = learning_report.digest(self.study["manifest"])
        empty = self.read()["impact"]
        self.assertEqual((empty["population"], empty["groups"], empty["pairs"]), (0, [], []))
        self.access["views"] = []
        self.assertNotIn("impact", self.read())


def browser():
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        access, _ = sample(home, ROOT)
        study = known_study(home)
        write(home / "learning.json", study)
        write(home / "access.json", dict(access, views=["impact"], learning_digest=events.digest(study)))
        with running([home]) as server:
            params = dict(port=server.server_port, token=server.token, home=tmp)
            subprocess.run(["node", str(Path(__file__).with_name("dashboard_browser.mjs")), "--impact"],
                           input=json.dumps(params), text=True, check=True, timeout=60)


if __name__ == "__main__":
    if "--browser" in sys.argv:
        browser()
    else:
        unittest.main()
