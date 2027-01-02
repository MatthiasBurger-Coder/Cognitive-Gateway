"""Synthetic operator records. Never use as a qualification or a real grant."""
from contextlib import closing, contextmanager, redirect_stdout
from http.client import HTTPConnection
from io import StringIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "tests/scripts")]
import dashboard as app
import dashboard_events as events
import codex_gateway_hook as hook
import learning_report
from test_learning_report import data
from test_transfer_pilot import fixture


def write(path, obj):
    path.write_text(json.dumps(obj))
    path.chmod(0o600)


def sample(directory, root):
    scope = events.digest(str(root))
    ids = [events.digest(scope, i) for i in range(32)]
    task, source, rev, origin, outcome, decision, receipt, presentation, change = ids[:9]
    now = int(time.time())
    memory = [dict(id=i, turn=task, source=source, revision=rev, at=now, kind="git_cochange",
                   freshness="current", reason="history", path="/private/hidden") for i in ids[9:]]
    lesson = dict(id=ids[-1], turn=task, source=source, revision=rev, at=now-80, review="approved",
                  validation_ref=ids[12], review_ref=ids[13], eligibility="eligible",
                  constraint="revision", capture="recovered", reviewed=now-70, recalled=now,
                  origin=origin, outcome=outcome)
    row = dict(turn=task, scope=scope, session=ids[10], stage="no_match", source="receipt", at=now)
    snapshot = dict(scope=scope, revision=rev, at=now, events=[row,dict(row,stage="submitted",at=now-100),row],
                    memory=memory, lessons=[lesson, lesson],
                    selected=dict(task=task, turn=task, decision=decision, receipt=receipt))
    write(directory / "snapshot.json", snapshot)
    study = data()
    pair = fixture()["pair"]
    pair["control"]["tokens"] = 20
    pair["assisted"]["tokens"] = 33
    study.update(scope=scope, at=now, pairs=[pair, pair])
    write(directory / "learning.json", study)
    access = dict(scope=scope, expires=now+600, references=ids, views=list(app.VIEWS), revision=rev,
                  frozen=learning_report.digest(study["manifest"]), learning_digest=events.digest(study))
    write(directory / "access.json", access)
    write(directory / "decision.json", dict(workspace=str(root), decision_record=str(directory / "record.json")))
    write(directory / "record.json", snapshot["selected"])
    return access, snapshot


@contextmanager
def running(paths):
    with app.serve(paths) as server:
        thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": .03})
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


class Dashboard(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.access, self.bundle = sample(self.home, ROOT)
        self.scope = self.access["scope"]
        self.ids = self.access["references"]

    def read(self):
        return app.snapshot(self.home, self.scope)

    def test_scoped_projection(self):
        result = self.read()
        self.assertNotIn("/private", json.dumps(result))
        self.assertEqual([r["stage"] for r in result["live"]], ["submitted", "no_match"])
        self.assertEqual(len(result["lessons"]), 1)
        self.assertEqual(len(result["memory"]), 23)
        self.assertEqual(result["unavailable"], ["decisions"])
        self.assertEqual(result["impact"]["pairs"], [dict(client="codex", seconds=-10, tokens=13)])
        self.assertEqual(result["impact"]["groups"][0]["first_pass"]["unknown"], 1)
        self.ids.remove(self.ids[1])
        write(self.home / "access.json", self.access)
        self.assertEqual(self.read()["memory"], [])
        self.assertEqual(self.read()["lessons"], [])
        with self.assertRaises(PermissionError):
            app.snapshot(self.home, "e"*64)

    def test_lesson_eligibility_requires_distinct_visible_owner_records(self):
        lesson = self.bundle["lessons"][0]
        self.assertEqual(self.read()["lessons"][0]["eligibility"], "eligible")
        for change in (dict(review="pending"), dict(capture="interrupted"), dict(reviewed=None),
                       dict(review_ref=lesson["validation_ref"]), dict(constraint="unknown")):
            with self.subTest(change=change):
                with self.assertRaises(ValueError):
                    app.knowledge([dict(lesson, **change)], set(self.ids), lesson=True)
        for status in ("pending", "rejected", "stale"):
            row = dict(lesson, review=status, eligibility="ineligible")
            projected = app.knowledge([row], set(self.ids), lesson=True)[0]
            self.assertEqual(projected["review"], status)
            self.assertIsNone(projected["recalled"])
        legacy = {k:v for k,v in lesson.items() if k not in ("validation_ref", "review_ref", "eligibility")}
        self.assertEqual(app.knowledge([legacy], set(self.ids), lesson=True)[0]["eligibility"], "unknown")
        for key in ("review_ref", "validation_ref"):
            self.assertEqual(app.knowledge([lesson], set(self.ids)-{lesson[key]}, lesson=True), [])

    def test_equal_second_turns_preserve_observation_order(self):
        first = dict(self.bundle["events"][0], turn="f"*64, stage="unavailable")
        next_turn = dict(first, turn="a"*64, stage="hit")
        rows = [first, next_turn, first, dict(first, at=first["at"]-5, stage="submitted")]
        self.assertEqual([e["stage"] for e in app.project_events(rows, self.scope)],
                         ["submitted", "unavailable", "hit"])

    def test_diagnostics_cannot_assert_retrieval_or_verification(self):
        for stage in ("hit", "no_match", "verified"):
            with self.assertRaises(ValueError):
                app.project_events([dict(self.bundle["events"][0], source="diagnostic", stage=stage)],
                                   self.scope)

    def test_revoked_dependency_and_missing_observations(self):
        self.bundle["memory"][0]["requires"] = [self.ids[3]]
        self.ids.remove(self.ids[3])
        write(self.home / "access.json", self.access)
        write(self.home / "snapshot.json", self.bundle)
        self.assertEqual(len(self.read()["memory"]), 22)
        self.assertEqual(self.read()["lessons"], [])
        study = events.read_private(self.home / "learning.json")
        study["pairs"][0]["assisted"]["tokens"] = None
        study["pairs"] = study["pairs"][:1]
        write(self.home / "learning.json", study)
        write(self.home / "access.json", dict(self.access, learning_digest=events.digest(study)))
        self.assertEqual(self.read()["impact"]["pairs"], [])
        self.assertEqual(self.read()["impact"]["unmatched"], 1)

    def test_fail_closed_and_recovery(self):
        file = self.home / "access.json"
        file.chmod(0o644)
        with self.assertRaises(PermissionError):
            self.read()
        write(file, dict(self.access, expires=0))
        with self.assertRaises(PermissionError):
            self.read()
        write(file, self.access)
        with patch.object(app, "grant", side_effect=[self.access, dict(self.access, views=[])]):
            with self.assertRaises(PermissionError):
                self.read()
        write(self.home / "learning.json", dict(data(),scope=self.scope,at=0))
        self.assertIn("impact",self.read()["unavailable"])
        (self.home / "snapshot.json").unlink()
        (self.home / "snapshot.json").symlink_to(file)
        with self.assertRaises(OSError):
            self.read()
        (self.home / "snapshot.json").unlink()
        sample(self.home, ROOT)
        self.assertEqual(len(self.read()["lessons"]),1)

    def test_hook_match_and_retry(self):
        event = dict(session_id="test", turn_id="one", hook_event_name="UserPromptSubmit",prompt="secret text")
        projection = hook.PromptContext("outline", hook.delivery_outcome("unavailable","timeout"), True)
        with (
            patch.dict(os.environ, CG_DASHBOARD_DIR=str(self.home), CG_CODEX_SUMMARY="1"),
            patch.object(hook, "prompt_context", return_value=projection),
            patch.object(hook, "suggest_verification", return_value="private file"),
            redirect_stdout(StringIO()) as out,
        ):
            hook.handle(event)
            hook.handle(event)
        rows = events.journal(self.home)
        self.assertEqual([r["stage"] for r in rows], ["submitted","timeout","verification_suggested"])
        self.assertIn(rows[0]["turn"][:12],json.loads(out.getvalue().splitlines()[0])["systemMessage"])
        self.assertNotIn("secret",json.dumps(rows))
        self.assertNotIn("private",json.dumps(rows))
        with patch.dict(os.environ, CG_DASHBOARD_DIR=str(self.home)):
            self.assertIsNone(events.record(ROOT.parent,"test","one","hook",["hit"],time.time()))
        self.assertEqual(events.journal(self.home),rows)

    def test_decision_visibility(self):
        selected = self.bundle["selected"]
        row = dict(recommendation=self.ids[11],source=self.ids[1],revision=self.ids[2],
                   presentation=self.ids[7],influence="applied",change=self.ids[8])
        result = dict(version=1,decision=selected["decision"],lookup="hit",contributions=[row])
        def read():
            with patch.object(subprocess,"run",return_value=subprocess.CompletedProcess([],0,json.dumps(result))) as run:
                value = app.decision(self.home, "cg-verify-development", selected, set(self.ids), self.scope)
                self.assertEqual(run.call_args.args[0][1],"--explain")
                return value
        self.assertEqual(read()["contributions"][0]["influence"],"applied")
        self.ids.remove(row["change"])
        self.assertEqual(read()["contributions"][0]["influence"],"unknown")
        result["lookup"]="unavailable"
        self.assertEqual(read()["contributions"],[])
        selected["receipt"]="0"*64
        with self.assertRaises(ValueError):
            read()

    @unittest.skipUnless(os.environ.get("CG_CODEX_CLI") and os.environ.get("CG_EDIT_BIN"),
                         "Requires installed Codex and both turn engines")
    def test_installed_turns_survive_monitor_restart(self):
        import test_turn_supervisor as pilot

        trial = pilot.Turns()
        self.addCleanup(trial.doCleanups)
        trial.setUp()
        access = dict(scope=events.digest(str(trial.project)), expires=int(time.time())+600, views=["live"])
        write(self.home / "access.json", access)
        display = StringIO()
        with (
            patch.dict(os.environ, CG_DASHBOARD_DIR=str(self.home)),
            pilot.redirect_stderr(display),
            pilot.activate(trial.home, "codex", trial.project, launch=trial.launch) as session,
            pilot.supervise(session, git=trial.git, lookup=trial.lookup) as owner,
        ):
            for status in ("hit", "no_match", "denied", "optional_unavailable", "hit"):
                trial.reply = status
                if status in ("denied", "optional_unavailable"):
                    with self.assertRaises(pilot.Drift):
                        owner.submit("Show current context", trial.solve)
                else:
                    owner.submit("Show current context", trial.solve)
                with running([self.home]) as server, closing(HTTPConnection(*server.server_address)) as c:
                    c.request("GET", "/v1/snapshot/"+access["scope"],
                              headers={"Authorization": "Bearer "+server.token})
                    response = c.getresponse()
                    self.assertEqual(response.status, 200)
                    rows = json.loads(response.read())["live"]
                    self.assertEqual(rows[-1]["stage"], "unavailable" if status=="optional_unavailable" else status)
                    self.assertIn(rows[-1]["turn"][:12], display.getvalue().splitlines()[-1])
        self.assertEqual(trial.sequence.count("solve"), 3)
        self.assertEqual(len(rows), 10)
        self.assertNotIn("Show current context", json.dumps(rows))

    def test_http_scope_and_revocation(self):
        other = self.home / "other"
        other.mkdir(mode=0o700)
        second, _ = sample(other,other)
        with running([self.home,other]) as server:
            url = "/v1/snapshot/"+self.scope
            def get(path=url, method="GET", **headers):
                with closing(HTTPConnection(*server.server_address,timeout=3)) as c:
                    c.request(method,path,headers={"Authorization":"Bearer "+server.token,**headers})
                    response=c.getresponse()
                    return response.status,response.read()
            self.assertEqual(get(Authorization="")[0],403)
            self.assertEqual(get(Origin="https://invalid.example")[0],403)
            self.assertEqual(get(Host="other.local")[0],403)
            self.assertEqual(get(method="POST")[0],501)
            self.assertEqual(get("/v1/snapshot/../access.json")[0],403)
            status, body=get()
            self.assertEqual(status,200)
            self.assertNotIn(second["scope"].encode(),body)
            self.assertNotIn(server.token.encode(),body)
            self.assertNotIn(b"/private",body)
            write(self.home / "access.json",dict(self.access,expires=0))
            self.assertEqual(get()[0],403)
            self.assertEqual(json.loads(get("/v1/scopes")[1]),[second["scope"]])


def browser():
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        other=base/"other"
        other.mkdir(mode=0o700)
        first,primary=sample(base,ROOT)
        second,secondary=sample(other,other)
        # Identical private filenames, independent references and result counts.
        primary["memory"][0].update(kind="test_execution",reason="verification",freshness="partial")
        primary["memory"][1]["freshness"]="stale"
        secondary["memory"]=secondary["memory"][:1]
        write(base/"snapshot.json", primary)
        write(other/"snapshot.json", secondary)
        with running([base,other]) as server:
            params=dict(port=server.server_port,token=server.token,scope=first["scope"],
                        other=second["scope"],home=tmp,source=first["references"][1],
                        revision=first["revision"],otherSource=second["references"][1])
            subprocess.run(["node",str(Path(__file__).with_name("dashboard_browser.mjs"))],
                           input=json.dumps(params),text=True,check=True,timeout=60)


if __name__=="__main__":
    if "--browser" in sys.argv:
        browser()
    else:
        unittest.main()
