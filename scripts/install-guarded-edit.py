"""Install a private snapshot of the guarded command from a trusted checkout."""
from pathlib import Path
import os
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCES = (
    "scripts/guarded_edit.py", "scripts/edit_consultation.py", "scripts/edit_client.py", "scripts/edit_notice.py",
    "scripts/regression_warning.py", "scripts/local_admission.py", "scripts/project_snapshot.py",
    "scripts/publish-local-project-facts.py", "scripts/codex_gateway_hook.py",
    "examples/pi-local/cg-edit.ts",
)


def install():
    if sys.platform != "linux" or sys.version_info < (3, 11):
        raise SystemExit("Requires Linux and Python 3.11+")
    prefix = Path.home() / ".local"
    for folder in (prefix, prefix / "bin", prefix / "lib"):
        folder.mkdir(exist_ok=True, mode=0o700)
        if (folder.resolve() != folder or folder.stat().st_uid != os.getuid()
                or folder.stat().st_mode & 0o022):
            raise SystemExit("Unsafe installation directory")
    command = prefix / "bin/cg-guarded-edit"
    if os.path.lexists(command):
        raise SystemExit(f"Refusing to overwrite {command}")
    bundle = Path(tempfile.mkdtemp(prefix="cg-guarded-edit-", dir=prefix / "lib"))
    for source in SOURCES:
        target = bundle / source
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((ROOT / source).read_bytes())
    entry = bundle / "launch"
    entry.write_text(f"#!{sys.executable} -IB\n"
                     "from pathlib import Path\nimport runpy\n"
                     "script = Path(__file__).resolve().parent / 'scripts/guarded_edit.py'\n"
                     "runpy.run_path(str(script), run_name='__main__')\n")
    entry.chmod(0o700)
    command.symlink_to(entry)
    print(f"{command} -> {entry}")


if __name__ == "__main__":
    install()
