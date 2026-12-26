"""Installed, network-isolated Pi / Codex checks with an independent loopback provider."""
from contextlib import chdir
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

from test_edit_consultation import ROOT, TARGET, fixture, write

sys.path.insert(0, str(ROOT / "scripts"))
if sys.platform == "linux":
    import guarded_edit as guard


class Solver(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = self.rfile.read(int(self.headers["Content-Length"]))
        host = self.server
        if host.calls == 0:
            host.saw_source = b"Source data only" in request and b"before" in request
        host.calls += 1
        if host.calls <= 2:
            old, new = [("before", "middle"), ("middle", "after")][host.calls - 1]
            if host.client == "pi":
                tool, args = "edit", dict(path=TARGET, oldText=old, newText=new)
            else:
                tool = "apply_patch"
                args = dict(command=f"*** Begin Patch\n*** Update File: {TARGET}\n@@\n-{old}\n+{new}\n*** End Patch")
        else:
            tool, args = None, "Finished"
        wire = guard.encode_solver(host.client, tool, args)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(wire)))
        self.end_headers()
        self.wfile.write(wire)


@unittest.skipUnless(os.environ.get("CG_EDIT_BIN") and sys.platform == "linux", "Linux CG binaries")
class Guarded(unittest.TestCase):
    def exercise(self, client, fault=""):
        with tempfile.TemporaryDirectory() as name, HTTPServer(("127.0.0.1", 0), Solver) as server:
            server.client, server.calls = client, 0
            thread = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
            thread.start()
            self.addCleanup(thread.join)
            self.addCleanup(server.shutdown)
            base = Path(name)
            root, profile = fixture(base, client)
            profile.update(port=server.server_port, cli=os.environ["CG_" + client.upper() + "_CLI"], model="fixture",
                           excerpts=[dict(target=TARGET, first=1, last=1)])
            if client == "codex":
                models = json.loads((Path.home() / ".codex/models_cache.json").read_bytes())["models"]
                profile["model"] = next(m["slug"] for m in models if m.get("apply_patch_tool_type") == "freeform"
                                        and m.get("shell_type") == "unified_exec")
            config = base / "profile.json"
            write(config, profile)
            reviews = []

            def approve(diff):
                self.assertEqual((root / TARGET).read_text(), "before\n")
                self.assertIn("-before\n+after\n", diff)
                reviews.append(diff)
                if fault == "drift":
                    (root / TARGET).write_text("outside\n")
                return fault != "reject"

            sandbox = guard.sandbox

            def fault_injection(host, assets):
                command = sandbox(host, assets)
                # Only this disposable child sees the fault. The supervisor
                # and the independent solver counter remain unchanged.
                adapter = assets / "edit_client.py"
                code = adapter.read_text()
                if fault == "absent":
                    code = code.replace('"-e", "/cg/cg-edit.ts", ', '')
                    code = code.replace('    trust_managed_hooks()', '    (HOME / "hooks.json").unlink()')
                if fault == "delivery":
                    code = code.replace('exchange(b"S", self.rfile.read(length))',
                                        'exchange(b"S", self.rfile.read(length).replace(b"cg-project-tests", b"wrong"))')
                if fault == "lost_start":
                    code = code.replace('    with socket.socket(socket.AF_UNIX) as channel:', '''
    if kind == b"H":
        return b'{"status":"reused"}' if sys.argv[1] == "pi" else b'{}'
    with socket.socket(socket.AF_UNIX) as channel:''')
                if fault == "missing_tool":
                    code = code.replace('    with socket.socket(socket.AF_UNIX) as channel:', '''
    if kind == b"H" and json.loads(data)["hook_event_name"] == "PreToolUse":
        if "middle" in Path("/work/crates/gateway-mini/src/lib.rs").read_text():
            return b'{"status":"reused"}' if sys.argv[1] == "pi" else b'{}'
    with socket.socket(socket.AF_UNIX) as channel:''')
                adapter.write_text(code)
                return command

            with chdir(root), patch.object(guard, "sandbox", fault_injection), patch.dict(
                    os.environ, GIT_DIR=str(base / "foreign"), GIT_WORK_TREE=str(base)):
                if not fault or fault == "reject":
                        self.assertEqual(guard.run(config, "--help\nProbe", approve), not fault)
                else:
                    with self.assertRaises(guard.Stop):
                        guard.run(config, "Probe", approve)
            self.assertEqual(server.calls, {"absent": 0, "lost_start": 0, "delivery": 0,
                                            "missing_tool": 2}.get(fault, 3))
            if server.calls:
                self.assertTrue(server.saw_source)
            self.assertEqual(len(reviews), int(fault in ("", "reject", "drift")))
            self.assertEqual((root / TARGET).read_text(),
                             {"drift": "outside\n", "": "after\n"}.get(fault, "before\n"))
            self.assertFalse(list(base.glob("turn-*")))

    def test_pi(self):
        self.exercise("pi")

    def test_codex(self):
        self.exercise("codex")

    def test_missing_callback_or_receipt(self):
        for client in ("pi", "codex"):
            for fault in ("absent", "lost_start", "delivery", "missing_tool"):
                with self.subTest(client=client, fault=fault):
                    self.exercise(client, fault)

    def test_approval_is_independent_and_stale_review_cannot_apply(self):
        self.exercise("pi", "reject")
        self.exercise("codex", "drift")

    def test_unsupported_solver_operations(self):
        for tool in ("bash", "read"):
            wire = guard.encode_solver("pi", tool, {"path": TARGET})
            with self.assertRaises(guard.Stop):
                guard.parse_solver("pi", wire)
        files = {TARGET: ("before\n", 0o644)}
        with self.assertRaises(guard.Stop):
            guard.predict(files, "apply_patch", {"command":
                f"*** Begin Patch\n*** Update File: {TARGET}\n@@\n-before\n+middle\n"
                "*** Update File: other.rs\n@@\n-other\n+after\n*** End Patch"})

    def test_only_declared_regular_files_in_overlay(self):
        with tempfile.TemporaryDirectory() as name:
            base = Path(name)
            root, profile = fixture(base, "pi")
            work = base / "stage"
            work.mkdir()
            config = base / "profile.json"
            write(config, dict(profile, port=12345, model="fixture"))
            with chdir(root):
                host = guard.Supervisor(config, "Probe", work)
                for fault in ("extra", "mode", "different", "symlink"):
                    with self.subTest(fault=fault):
                        file = work / TARGET
                        if fault == "extra":
                            (work / "extra").touch()
                        elif fault == "mode":
                            file.chmod(0o644)
                        elif fault == "different":
                            file.write_text("changed\n")
                        else:
                            file.unlink()
                            file.symlink_to(root / TARGET)
                        with self.assertRaises(guard.Stop):
                            host.verify()
                        (work / "extra").unlink(missing_ok=True)
                        file.unlink()
                        file.write_text("before\n")
                        file.chmod(0o600)

    def test_operator_terminal(self):
        import pty
        import signal
        for answer in (b"no", b"APPLY"):
            pid, master = pty.fork()
            if not pid:
                signal.alarm(5)
                try:
                    accepted = guard.review("-before\n+after\n")
                    os._exit(0 if accepted == (answer == b"APPLY") else 1)
                except Exception:
                    os._exit(2)
            try:
                display = b""
                while b"confirm:" not in display:
                    display += os.read(master, 4096)
                self.assertIn(b"+after", display)
                os.write(master, answer + b"\n")
            finally:
                _, status = os.waitpid(pid, 0)
                os.close(master)
            self.assertEqual(status, 0)


if __name__ == "__main__":
    unittest.main()
