"""Linux foundation gate. Installed model clients are qualified separately."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_edit_consultation import ROOT, Consultation, fixture
from test_guarded_edit import Guarded


def check_install():
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home)
        install = [sys.executable, "-IB", ROOT / "scripts/install-guarded-edit.py"]
        prefix = Path(home) / ".local"
        prefix.mkdir()
        prefix.chmod(0o777)
        if not subprocess.run(install, cwd=home, env=env).returncode:
            raise SystemExit("Accepted a writable installation root")
        prefix.chmod(0o700)
        subprocess.run(install, cwd=home, env=env, check=True)
        cmd = Path(home) / ".local/bin/cg-guarded-edit"
        subprocess.run([cmd, "--help"], cwd=home, env=env, check=True)
        if subprocess.run([cmd, "missing", "probe"], cwd=home, env=env).returncode != 2:
            raise SystemExit("Missing profile did not stop the launcher")
        if not subprocess.run(install, cwd=home, env=env).returncode:
            raise SystemExit("Overwrote an existing installation")
        root, _ = fixture(Path(home), "pi")
        bridge = cmd.resolve().parent / "scripts/edit_consultation.py"
        event = dict(cwd=str(root), session_id="install", turn_id="first",
                     hook_event_name="UserPromptSubmit", prompt="Probe installed bridge")
        result = subprocess.run([sys.executable, "-IB", bridge, "pi", Path(home) / "profile.json"],
                                input=json.dumps(event), cwd=root, env=env, text=True,
                                capture_output=True, check=True, timeout=6)
        if json.loads(result.stdout)["status"] != "current":
            raise SystemExit("No current receipt from installed bridge")


if __name__ == "__main__":
    binaries = Path(os.environ["CG_EDIT_BIN"])
    for name in ("cg-mcp", "cg-edit"):
        if not binaries.is_absolute() or not os.access(binaries / name, os.X_OK):
            raise SystemExit(f"Missing executable {name}")
    check_install()
    tests = unittest.defaultTestLoader.loadTestsFromTestCase(Consultation)
    if not tests.countTestCases():
        raise SystemExit("No bridge tests discovered")
    for case in ("test_operator_terminal", "test_only_declared_regular_files_in_overlay",
                 "test_unsupported_solver_operations"):
        tests.addTest(Guarded(case))
    result = unittest.TextTestRunner(verbosity=2).run(tests)
    sys.exit(int(bool(result.skipped) or not result.wasSuccessful()))
