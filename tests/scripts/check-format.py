"""Check the index against HEAD (pre-commit) or a CI base commit."""

import argparse
import os
import subprocess
import sys


def git(*args):
    return subprocess.check_output(["git", *args])


def check(base):
    diff = ["diff", "--cached", "--no-ext-diff", *base]
    failed = subprocess.call(["git", *diff, "--check", "--"]) != 0
    # Raw records give the staged object ID even for partially staged files.
    records = iter(git(*diff, "--raw", "--no-abbrev", "--no-renames", "-z", "--").split(b"\0"))
    for header in records:
        if not header:
            break
        path = os.fsdecode(next(records))
        _, mode, _, oid, _ = header.split()
        if not mode.startswith(b"100"):  # deletion, symlink or gitlink
            continue
        if path.endswith((".png", ".jpg", ".mp4")):
            continue
        data = git("cat-file", "blob", oid.decode())
        if b"\0" in data[:8000]:  # Git's automatic binary detection
            continue
        if b"\r" in data:
            print(f"{path!r}: staged text must use LF", file=sys.stderr)
            failed = True
        if path.endswith(".rs"):
            # In stdin mode rustfmt --check can print a diff and exit zero.
            result = subprocess.run(
                ["rustfmt", "--edition", "2024", "--config", "newline_style=Unix"],
                input=data, stdout=subprocess.PIPE,
            )
            if result.returncode or result.stdout != data:
                print(f"{path!r}: rustfmt failed", file=sys.stderr)
                failed = True
    return failed


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="CI comparison commit")
    args = parser.parse_args()
    base = []
    if args.base is not None:
        commit = git("rev-parse", "--verify", "--end-of-options", args.base + "^{commit}")
        base.append(commit.decode().strip())
    sys.exit(check(base))
