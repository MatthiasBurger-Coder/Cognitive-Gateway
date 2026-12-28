"""Private, advisory-only warning receipts for an already admitted #483 match."""
import json
from pathlib import Path
import re

from local_admission import read_admission, write_candidate
from project_snapshot import digest

RISKS = {
    "compatibility": "compatibility regression",
    "incorrect_result": "incorrect result",
    "missing_validation": "missing validation",
    "data_loss": "data loss",
}


def claim(profile, workspace, root, lesson, risk):
    """Claim once across both clients. Never return an edit-policy decision."""
    if not risk or not profile.get("warning_directory"):
        return None
    try:
        directory = Path(profile["warning_directory"])
        action = lesson["add_test"]
        module, job = action["module"], action["test"]
        if (directory.resolve(strict=True) != directory or directory.is_relative_to(root)
                or directory.stat().st_mode & 0o077
                or not re.fullmatch(r"[a-zA-Z0-9._/-]{1,256}", module)
                or not re.fullmatch(r"[a-zA-Z0-9._ ()-]{1,128}", job)
                or not re.fullmatch(r"lesson-[0-9a-f]{64}", lesson["id"])):
            return None
        scope = digest([workspace, profile["recall"]["repository"]])
        generation = digest([lesson["id"], lesson["revision"], lesson["evidence"], lesson["policy"]])
        key = digest([scope, module, action["constraints_digest"], risk, generation])
        message = (f"Regression risk in {module} under the same constraints and policy "
                   f"({RISKS[risk]}). Check the {job} test job. "
                   f"Local source {lesson['id']}. Advisory only. Warning {key}.")
        # O_EXCL in write_candidate is the shared claim. Persist no edit or prompt.
        write_candidate(directory / ("warning-" + key), json.dumps(
            dict(id=key, scope=scope, risk=risk, generation=generation, effect="unknown")))
        return message
    except (KeyError, OSError, TypeError, ValueError, RuntimeError):
        # Contention, missing storage or malformed optional data cannot veto an edit.
        return None


def observe(directory, key, effect, evidence):
    """Operator-only, immutable observation for #539. No prevention or repair credit."""
    if (effect not in ("changed_decision", "dismissed")
            or not all(re.fullmatch(r"[0-9a-f]{64}", s) and s != "0" * 64 for s in (key, evidence))):
        raise ValueError("invalid observation")
    record = json.loads(read_admission(directory / ("warning-" + key)))
    if record["id"] != key or record["effect"] != "unknown":
        raise ValueError("unexpected warning")
    write_candidate(directory / ("effect-" + key),
                    json.dumps(dict(id=key, effect=effect, evidence=evidence)))
