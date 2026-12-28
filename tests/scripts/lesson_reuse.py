"""Independent QA comparison for the #483 add-one-test experiment."""

from dataclasses import dataclass
import json


@dataclass(frozen=True)
class Trial:
    run: str
    context: str
    # From the observed test plan and its decision record, outside the advice channel.
    tests: frozenset[str]
    cited_lesson: str | None = None


def compare_decisions(off: Trial, on: Trial, expected: dict) -> str:
    """Compare authorized trials after QA verifies the source, profiles and restart."""
    runs = {off.run, on.run, expected["run"]}
    if len(runs) != 3 or not all(run.strip() for run in runs):
        raise ValueError("missing or reused run")
    baseline, assisted = [
        json.loads(t.context.removeprefix("\nCG evidence only. No permissions. "))
        for t in (off, on)
    ]
    # The turn and the private profile digest change with the experiment arm.
    for receipt in (baseline, assisted):
        receipt["task"].pop("turn")
        receipt["task"].pop("policy")
    if baseline["task"] != assisted["task"] or off.cited_lesson is not None:
        raise ValueError("unpaired comparison")
    before = baseline["lookup"]["evidence"]
    after = assisted["lookup"]["evidence"].copy()
    if len(after) != len(before) + 1 or len(before) < 2:
        raise ValueError("expected one additional lesson")
    rationale, separator, payload = after.pop(2).partition("{")
    if (after != before or not rationale.strip() or not separator
            or json.loads(separator + payload) != expected):
        raise ValueError("unexpected evidence")
    if on.tests == off.tests:
        return "presentation"
    test = expected["add_test"]["test"]
    if not expected["id"] or on.cited_lesson != expected["id"] or on.tests != off.tests | {test}:
        raise ValueError("decision change cannot be attributed to this lesson")
    return "transfer"


if __name__ == "__main__":
    # Called by the PostgreSQL fixture with its disposable admission and real cg-local.
    import os
    from pathlib import Path
    import sys

    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
    import edit_consultation

    # The adapter clears the environment. Keep LLVM's output out of the
    # verified checkout without passing the test runner's other variables.
    if profile_file := os.environ.get("LLVM_PROFILE_FILE"):
        worker = edit_consultation.worker

        def coverage_worker(command, root):
            return worker(["/usr/bin/env", f"LLVM_PROFILE_FILE={profile_file}", *command], root)

        edit_consultation.worker = coverage_worker

    admission, binaries, expected = sys.argv[1:]
    if os.environ.get("CG_TEST_PUBLICATION") == "1":
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from test_lesson_publication import real_probe
        real_probe(admission, binaries, expected == "true")
    mapping, = json.loads(Path(admission).read_bytes())["mappings"]
    root = Path(mapping["repository"])
    for client, version in (("pi", "1.10.0"), ("codex", "0.180.0")):
        profile = dict(client=client, version=version, admission=admission,
                       mcp=str(Path(binaries) / "cg-mcp"), issue="#483", targets=["file"],
                       constraints=["No push"], recall=dict(session="second", repository=11, policy="a"*64))
        observed = edit_consultation.recall(profile, mapping, root)
        if expected == "true":
            assert observed["run"] == "run-second"
            assert observed["add_test"]["test"] == "quality (application)"
            profile["constraints"] = ["Other"]
            assert edit_consultation.recall(profile, mapping, root) is None
        else:
            assert observed is None
