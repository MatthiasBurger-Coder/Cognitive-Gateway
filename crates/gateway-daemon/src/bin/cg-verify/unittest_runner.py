"""Embedded in cg-verify. Only the bounded verdict goes to the result pipe."""

from contextlib import redirect_stdout
import hashlib
import json
from pathlib import Path
import sys
import unittest


def cases(group):
    for item in group:
        if isinstance(item, unittest.TestSuite):
            yield from cases(item)
        else:
            yield item


def main():
    directory, suite, *focus = sys.argv[1:]
    root = Path.cwd()
    loader = unittest.TestLoader()
    tests = loader.discover(str(root / "tests" / directory), pattern=suite + ".py")
    if loader.errors:
        for error in loader.errors:
            print(error, file=sys.stderr)
        return 2
    if focus:
        matches = [t for t in cases(tests) if t.id().lower() == focus[0]]
        if not matches:
            return 3
        if len(matches) != 1:
            return 2
        tests = unittest.TestSuite(matches)

    # Count executed Python files, not filenames mentioned in the prompt.
    files = set()
    prefix = str(root) + "/"

    def observe(frame, event, arg):
        if event == "call" and len(files) < 128:
            name = frame.f_code.co_filename
            if name.startswith(prefix) and name.endswith(".py"):
                files.add(name)

    sys.setprofile(observe)
    try:
        result = unittest.TextTestRunner(verbosity=2).run(tests)
    finally:
        sys.setprofile(None)
    failures = result.failures + result.errors
    if result.unexpectedSuccesses or result.expectedFailures:
        return 2
    paths = sorted(
        hashlib.sha256(path.relative_to(root).as_posix().encode()).hexdigest()
        for name in files
        if (path := Path(name)).is_file() and path.resolve() == path
    )
    verdict = {
        "tests": result.testsRun - len(result.skipped),
        "failed": len(failures),
        "first_failure": failures[0][0].id().lower() if failures else None,
        "files": paths[:56],
    }
    print(json.dumps(verdict), file=sys.__stdout__)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        # Keep test prints and diagnostics out of the structured response.
        raise SystemExit(main())
