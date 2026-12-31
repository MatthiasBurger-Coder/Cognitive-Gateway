"""Disposable real cg-mcp contract tests, no model credentials or production profiles."""
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from edit_notice import WARNING, notices
from project_snapshot import digest
from regression_warning import observe
from lesson_reuse import Trial, compare_decisions
BRIDGE = ROOT / "scripts/edit_consultation.py"
TARGET = "crates/gateway-mini/src/lib.rs"


def write(path, value):
    path.write_text(json.dumps(value))
    path.chmod(0o600)


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def fixture(base, client, *, with_tests=True):
    root = base / "work"
    root.mkdir()
    git(root, "init", "-q", "-b", "main")
    (root / "Cargo.toml").write_text('[workspace]\nmembers=["crates/gateway-mini"]\n')
    member = root / "crates/gateway-mini"
    (member / "src").mkdir(parents=True)
    (member / "tests").mkdir()
    (member / "Cargo.toml").write_text('[package]\nname="gateway-mini"\nversion="1.0.0"\n')
    if with_tests:
        (member / "tests/mini.rs").write_text("#[test] fn mini() {}\n")
    (root / TARGET).write_text("before\n")
    git(root, "add", ".")
    git(root, "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test")
    template = json.loads((ROOT / "examples/codex-local/admission.example.json").read_bytes())
    mapping = template["mappings"][0]
    mapping["repository"] = str(root)
    write(base / "original.json", template)
    store = base / "store"
    store.mkdir(mode=0o700)
    subprocess.run([sys.executable, "-B", ROOT / "scripts/publish-local-project-facts.py",
                    "--refresh", "--repository", root, "--admission", base / "original.json",
                    "--session", mapping["session_id"], "--store", store, "--output", base / "task.json"],
                   check=True, stdout=subprocess.DEVNULL)
    binaries = Path(os.environ["CG_EDIT_BIN"])
    profile = dict(client=client, version="1.10.0" if client == "pi" else "0.180.0",
                   repository=str(root), session=mapping["session_id"], admission=str(base / "task.json"),
                   mcp=str(binaries / "cg-mcp"), engine=str(binaries / "cg-edit"),
                   targets=[TARGET], issue="#479", requirements="r2", constraints=["No push"],
                   tests=["cargo test -p gateway-mini"], kind="gateway", enabled=True)
    write(base / "profile.json", profile)
    return root, profile


@unittest.skipUnless(sys.platform == "linux" and os.environ.get("CG_EDIT_BIN"), "build cg-edit and cg-mcp")
class Consultation(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name).resolve()
        self.root, self.profile = fixture(self.base, "pi")
        self.config = self.base / "profile.json"
        self.event = dict(session_id="test", turn_id="turn", cwd=str(self.root),
                          hook_event_name="UserPromptSubmit", prompt="private prompt")

    def test_windows_git_requires_windows_mount(self):
        self.profile["windows_git"] = True
        write(self.config, self.profile)
        self.assertIn("invalid_windows_git", self.invoke(code=2))

    def invoke(self, code=0, **changes):
        p = subprocess.run([sys.executable, "-IB", BRIDGE, self.profile["client"], self.config],
                           cwd=self.root, input=json.dumps({**self.event, **changes}), text=True,
                           timeout=5, capture_output=True)
        self.assertEqual(p.returncode, code, p.stderr)
        self.assertNotIn("private prompt", p.stdout + p.stderr)
        return json.loads(p.stdout) if p.stdout else p.stderr

    def tool(self, code=0, **changes):
        return self.invoke(code, hook_event_name="PreToolUse", tool_name="edit",
                           tool_input={"path": TARGET}, **changes)

    def test_advisory_tsw_clients_receive_only_the_selected_test_root(self):
        (self.root / "Cargo.toml").unlink()
        (self.root / "pyproject.toml").write_text(
            '[project]\nname="tiny-swarm-world"\n[tool.setuptools.package-dir]\n'
            'tiny_swarm_world="modules/tsw_core/src"\ntsw_core="modules/tsw_core"\n')
        roots = ["modules/tsw_core/tests", "modules/tsw_native_linux/tests"]
        (self.root / "pytest.ini").write_text("[pytest]\ntestpaths = " + " ".join(roots))
        for directory in roots:
            path = self.root / directory / "nested"
            path.mkdir(parents=True)
            (path / "test_example.py").touch()
        git(self.root, "add", ".")
        git(self.root, "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "TSW")
        task = self.base / "updated.json"
        subprocess.run([sys.executable, "-B", ROOT / "scripts/publish-local-project-facts.py",
                        "--refresh", "--repository", self.root, "--admission", self.profile["admission"],
                        "--session", self.profile["session"], "--store", self.base / "store", "--output", task],
                       check=True, stdout=subprocess.DEVNULL)
        self.profile.update(kind="advisory", admission=str(task), targets=["modules/tsw_core/src/upgrade.py"],
                            tests=["Product release policy"])
        for client, version in (("pi", "1.10.0"), ("codex", "0.180.0")):
            self.profile.update(client=client, version=version)
            write(self.config, self.profile)
            result = self.invoke(turn_id=client)
            context = result["context"] if client == "pi" else result["hookSpecificOutput"]["additionalContext"]
            self.assertIn(roots[0], context)
            self.assertNotIn(roots[1], context)
            self.assertNotIn("test_example", context)
            self.assertLessEqual(len(context.encode()), 4096)
            write(self.config, dict(self.profile, targets=["modules/tsw_native_linux/tools/upgrade.py"]))
            native = self.invoke(turn_id=client + "-native")
            self.assertIn(roots[1], str(native))
            self.assertNotIn(roots[0], str(native))
            write(self.config, dict(self.profile, targets=["notes.txt"]))
            self.assertIn("no_match", str(self.invoke(turn_id=client + "-unrelated")))

    def test_scoped_hit_and_reuse(self):
        hit = self.invoke()
        self.assertEqual(hit["status"], "current")
        self.assertIn("cg-project-tests", hit["context"])
        self.assertIn("crates/gateway-mini/tests", hit["context"])
        self.assertEqual(self.invoke(), hit)
        self.assertEqual(self.tool(), dict(status="reused", key=hit["key"]))
        metrics = json.loads(next(self.base.glob("turn-*")).read_bytes())["metrics"]
        self.assertTrue(metrics["hit"])
        self.assertEqual(metrics["reuse"], 1)
        self.assertTrue(0 <= metrics["lookup_ms"] <= 5000)
        self.assertNotIn("private prompt", str(metrics))
        git(self.root, "switch", "-qc", "another")
        self.assertNotEqual(self.tool()["key"], hit["key"])
        self.assertIn("missing_turn", self.tool(2, turn_id="foreign"))

    def test_project_identity_and_utf8_bounds(self):
        for client, version in (("pi", "1.10.0"), ("codex", "0.180.0")):
            with self.subTest(client=client):
                self.profile.update(client=client, version=version)
                write(self.config, self.profile)
                prompt = "é" * 4096
                hit = self.invoke(prompt=prompt, kind="advisory", enabled=False)
                context = hit["context"] if client == "pi" else hit["hookSpecificOutput"]["additionalContext"]
                self.assertIn('"mode":"mandatory"', context)
                self.assertIn("input_limit", self.invoke(2, prompt=prompt + "x"))
                for kind, reason in (("unknown", "invalid_identity"), ("gateway", "opted_out")):
                    write(self.config, dict(self.profile, kind=kind, enabled=False, mcp="/missing"))
                    self.assertIn(reason, self.invoke(2))
                self.assertFalse(list(self.base.glob("turn-*")))

    def lesson_fixture(self):
        # Substitute only the operator response. PostgreSQL coverage owns the signature.
        (self.base / "cg-mcp").symlink_to(self.profile["mcp"])
        operator = self.base / "cg-local"
        operator.write_text("""#!/usr/bin/python3 -I
import json, pathlib, sys
assert json.load(sys.stdin) == dict(session_id="first", issuer="operator", decision="inspect-experience")
print(pathlib.Path(__file__).with_name("response").read_text())
""")
        operator.chmod(0o700)
        response = self.base / "response"
        pin = dict(session="first", repository=11, policy="a" * 64)
        lesson = dict(id="lesson-483", source="github-11-480", run="run-first", revision=2,
                      policy=pin["policy"], scope="canonical-example", validation="independent",
                      evidence="snapshot", add_test=dict(module=TARGET, test="test",
                          checks=[1, 2, 3], constraints_digest=digest(["No push"])))
        report = dict(eligible=True, conflicts=[], lesson=lesson,
                      target=dict(session="first", revision=2, scope=lesson["scope"], snapshot="snapshot"))
        return response, pin, lesson, report

    def test_warning_is_advisory_once_per_shared_risk_generation(self):
        response, pin, lesson, report = self.lesson_fixture()
        self.profile.update(mcp=str(self.base / "cg-mcp"), recall=pin, constraints=["No push"],
                            warning_directory=str(self.base))
        lesson["id"] = "lesson-" + "a" * 64
        write(self.config, self.profile)
        write(response, dict(status="ok", result=report))
        self.invoke()
        self.assertNotIn("warning", self.tool())
        lesson["risk"] = "missing_validation"
        write(response, dict(status="ok", result=report))
        # The same generation can be withdrawn independently of the ordinary lesson.
        self.assertNotIn("Regression risk", str(self.invoke()))
        self.assertEqual(list(self.base.glob("warning-*")), [])
        first = self.tool()
        self.assertEqual(first["status"], "reused")
        self.assertIn("missing validation", first["warning"])
        self.assertIn(lesson["id"], first["warning"])
        self.assertIn(TARGET, first["warning"])
        self.assertIn("test job", first["warning"])
        record, = self.base.glob("warning-*")
        receipt = json.loads(record.read_text())
        self.assertEqual(receipt["effect"], "unknown")
        observe(self.base, receipt["id"], "dismissed", "a" * 64)
        with self.assertRaises(FileExistsError):
            observe(self.base, receipt["id"], "changed_decision", "b" * 64)
        self.assertNotIn("warning", self.tool())
        self.assertNotIn("warning", self.tool())

        self.profile.update(client="codex", version="0.180.0")
        write(self.config, self.profile)
        self.invoke()
        self.assertNotIn("Regression risk", str(self.tool()))
        lesson["id"] = "lesson-" + "b" * 64
        write(response, dict(status="ok", result=report))
        self.invoke(turn_id="new")
        updated = self.tool(turn_id="new")
        self.assertIn("Regression risk", updated["systemMessage"])
        self.assertNotIn("hookSpecificOutput", updated)
        self.assertEqual(len(list(self.base.glob("warning-*"))), 2)
        self.assertNotIn("Regression risk", str(self.tool(turn_id="new")))

        # A similar change under different constraints must not trigger the warning.
        self.profile["constraints"] = ["Different"]
        write(self.config, self.profile)
        lesson["id"] = "lesson-" + "c" * 64
        write(response, dict(status="ok", result=report))
        self.invoke(turn_id="safe")
        self.assertNotIn("Regression risk", str(self.tool(turn_id="safe")))
        self.assertEqual(len(list(self.base.glob("warning-*"))), 2)

    def test_lesson_rechecked_before_cached_edit(self):
        response, pin, lesson, report = self.lesson_fixture()
        for client, version in (("pi", "1.10.0"), ("codex", "0.180.0")):
            with self.subTest(client=client):
                self.profile.update(client=client, version=version, mcp=str(self.base / "cg-mcp"),
                                    recall=pin, constraints=["No push"])
                write(response, dict(status="ok", result=report))
                write(self.config, {**self.profile, "recall": None})
                baseline = self.invoke(turn_id="off")
                for field, value in (("constraints", ["Different"]), ("issue", "#480"),
                                     ("targets", ["notes.txt"]), ("recall", {**pin, "repository": 12}),
                                     ("recall", {**pin, "policy": "b" * 64})):
                    write(self.config, {**self.profile, field: value})
                    self.assertNotIn("lesson-483", str(self.invoke(turn_id=field + str(value))))
                write(self.config, self.profile)
                hit = self.invoke()
                self.assertIn("lesson-483", str(hit))
                self.assertIn("run-first", str(hit))
                self.assertIn("Same project", str(hit))
                def context(reply):
                    return reply["context"] if client == "pi" else reply["hookSpecificOutput"]["additionalContext"]

                # Synthetic independent decisions exercise the oracle, not installed transfer.
                off = Trial("off", context(baseline), frozenset({"lint"}))
                on = Trial("on", context(hit), off.tests | {"test"}, lesson["id"])
                self.assertEqual(compare_decisions(off, on, lesson), "transfer")
                unchanged = Trial("on", context(hit), off.tests, lesson["id"])
                self.assertEqual(compare_decisions(off, unchanged, lesson), "presentation")
                with self.assertRaises(ValueError):
                    compare_decisions(off, Trial("on", context(hit), on.tests), lesson)
                self.tool()
                row = self.base / ("turn-" + digest([client, self.event["session_id"]]))
                cached = row.read_bytes()
                write(response, dict(status="ok", result=dict(eligible=False,
                    dependency_error="CG_STALE_REVISION")))
                self.assertIn("superseded", self.tool(2))
                # Restore the complete old receipt after process exit. The next
                # edit must still recheck the withdrawn dependency before use.
                row.write_bytes(cached)
                row.chmod(0o600)
                self.assertIn("superseded", self.tool(2))
                self.assertNotIn("lesson-483", str(self.invoke(turn_id="after")))

    def test_failed_refresh_retires_receipt(self):
        self.invoke()
        self.profile["mcp"] = "/missing"
        write(self.config, self.profile)
        self.assertIn("dispatch_failed", self.tool(2))
        self.assertFalse(list(self.base.glob("turn-*")))

    def test_scoped_reuse_and_invalidation(self):
        wrapper = self.base / "count"
        wrapper.write_text("#!/usr/bin/python3 -I\nimport os,sys,pathlib\n"
                           "pathlib.Path(__file__).with_name('calls').open('a').write('x')\n"
                           f"binary={self.profile['mcp']!r}\nos.execv(binary,[binary,*sys.argv[1:]])\n")
        wrapper.chmod(0o700)
        self.profile["mcp"] = str(wrapper)
        write(self.config, self.profile)
        self.invoke()
        self.invoke()
        self.tool()
        self.assertEqual((self.base / "calls").read_text(), "x")
        for field, value in (("requirements", "r3"), ("constraints", ["review"]),
                             ("targets", [TARGET, "Cargo.toml"])):
            self.profile[field] = value
            write(self.config, self.profile)
            self.assertEqual(self.tool()["status"], "current")
            self.assertEqual(self.tool()["status"], "reused")
        self.assertEqual((self.base / "calls").read_text(), "xxxx")

    def test_branch_timeout_retires_advice_and_first_optional_loss_is_visible(self):
        wrapper = self.base / "slow"
        wrapper.write_text("""#!/usr/bin/python3 -I
import os,sys,pathlib,time
if not pathlib.Path(__file__).with_name("stall").exists():
    binary = %r
    os.execv(binary, [binary, *sys.argv[1:]])
sys.stdin.readline()
print('{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25"}}',flush=True)
sys.stdin.readline()
sys.stdin.readline()
time.sleep(10)
""" % self.profile["mcp"])
        wrapper.chmod(0o700)
        self.profile.update(kind="advisory", mcp=str(wrapper))
        write(self.config, self.profile)
        self.assertEqual(self.invoke()["status"], "current")
        git(self.root, "switch", "-qc", "other")
        (self.base / "stall").touch()
        self.assertIn("superseded", self.tool(2))
        self.assertIn("missing_turn", self.tool(2))
        self.assertIn("notice_unavailable", self.invoke(2, turn_id="lost"))
        self.assertFalse(list(self.base.glob("turn-*")))
        output = io.StringIO()
        with notices(self.base, output):
            self.assertEqual(self.invoke(turn_id="new"), {"status": "unassisted"})
            self.assertEqual(output.getvalue(), WARNING + "\n")

    def test_corrupted_snapshot_and_conflicting_replay(self):
        self.invoke()
        self.assertIn("conflicting_retry", self.invoke(2, prompt="different"))
        path = self.base / "task.json"
        admission = json.loads(path.read_bytes())
        for resource in admission["mappings"][0]["resources"]:
            resource["provenance"][0]["freshness"] = "historical"
        write(path, admission)
        self.assertIn("stale", self.invoke(2))

    def test_opt_out_and_explicit(self):
        self.assertIn("inspection", self.invoke(2, prompt="CG: inspect"))
        self.profile.update(enabled=False, mcp="/missing")
        write(self.config, self.profile)
        self.assertIn("opted_out", self.invoke(2))
        self.profile["kind"] = "advisory"
        write(self.config, self.profile)
        self.assertIn("inspection", self.invoke(2, prompt="CG: inspect"))
        self.assertIn("missing_turn", self.tool(2))
        self.assertEqual(self.invoke(), {"status": "disabled"})
        self.assertEqual(self.tool(), {"status": "disabled"})

    def test_codex_contract(self):
        self.profile.update(client="codex", version="0.180.0")
        write(self.config, self.profile)
        self.assertIn("cg-project-tests", self.invoke()["hookSpecificOutput"]["additionalContext"])
        self.assertEqual(self.invoke(hook_event_name="PreToolUse", tool_name="apply_patch",
                                     tool_input={"command": "*** Update File: " + TARGET}), "")

    def test_no_match_and_foreign(self):
        self.profile["targets"] = ["notes.txt"]
        write(self.config, self.profile)
        self.assertIn("no_match", self.invoke()["context"])
        self.assertIn("unverified_target", self.tool(2))
        self.assertIn("foreign_workspace", self.invoke(2, cwd=str(self.base)))

    def test_prompt_limits_and_dirty(self):
        self.invoke(prompt="ä" * 4096)
        self.assertIn("input_limit", self.invoke(2, prompt="ä" * 4096 + "a"))
        self.invoke()
        (self.root / TARGET).write_text("changed")
        self.tool(2)
        self.assertFalse(list(self.base.glob("turn-*")))


if __name__ == "__main__":
    unittest.main()
