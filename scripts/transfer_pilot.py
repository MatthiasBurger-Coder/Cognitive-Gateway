"""Reconcile sanitized operator evidence offline. Never launch either arm."""
import json
import re
import sys


def require(condition):
    if not condition:
        raise ValueError("incomplete or inconsistent evidence")


def reference(value):
    require(isinstance(value, str) and re.fullmatch("[a-f0-9]{64}", value))
    return value


def count(value):
    require(type(value) is int and value >= 0)
    return value


def comparison(pair):
    for field in ("authorization", "isolation", "frozen_inputs"):
        reference(pair[field])
    require(pair["control_exposed"] is False and pair["control_learning"] is False)
    control, assisted = pair["control"], pair["assisted"]
    fields = ("task", "revision", "build", "model", "tools", "budget", "prompt")
    controls = {k: reference(control[k]) for k in fields}
    require(all(v == assisted[k] for k, v in controls.items()))
    require(control["client"] == assisted["client"] in ("pi", "codex"))
    require(control["context"] is False and assisted["context"] is True)
    require(reference(control["run"]) != reference(assisted["run"]))
    sample = dict(controls, client=control["client"])
    for metric in ("rework", "seconds", "tokens"):
        left, right = (arm.get(metric) for arm in (control, assisted))
        for value in (left, right):
            if value is not None:
                count(value)
        sample[metric] = [left, right, None if None in (left, right) else right - left]
    for key, arm in (("control", control), ("assisted", assisted)):
        sample[key] = {k: reference(arm[k]) for k in ("run", "decision", "direct_reads")}
    sample["retrieval"] = reference(assisted["retrieval"])
    sample["changed"] = control["decision"] != assisted["decision"]
    return sample


def reconcile(record):
    require(record["version"] == "pilot-v1")
    a, b = record["source"], record["target"]
    for field in ("issue", "pr", "session", "checkout"):
        require(a[field] != b[field])
    for task in (a, b):
        for field in ("issue", "pr"):
            require(count(task[field]) > 0)
        for field in ("session", "checkout", "revision", "owner", "admission", "call"):
            reference(task[field])
    require({a["client"], b["client"]} == {"pi", "codex"})
    require(a["owner"] == b["owner"])
    require(reference(a["verifier_checkout"]) not in (a["checkout"], b["checkout"]))
    require(a["pr_open"] is True and a["checkouts_current"] is True)
    require(reference(a["lesson"]) == b["retrieved"] == b["applied"])
    require(reference(a["actor"]) != reference(a["verifier"]))
    events = ("freeze", "pre_edit", "patch_review", "verification", "capture",
              "curation", "restart", "revalidation", "retrieval", "decision")
    timeline = record["timeline"]
    times = [count(timeline[key]["sequence"]) for key in events]
    require(times == sorted(set(times)))
    evidence = {key: reference(timeline[key]["proof"]) for key in events}
    require(len(set(evidence.values())) == len(events))
    for key in ("denial", "opt_out", "ongoing", "owner_denial", "stale_denial"):
        evidence[key] = reference(record[key])
    pair = comparison(record["pair"])
    require(pair["task"] == reference(b["task"]) and pair["revision"] == b["revision"])
    require(pair["client"] == b["client"])
    fields = ("issue", "pr", "client", "revision", "session", "call")
    return {"version": "pilot-v1", "lesson": a["lesson"], "proof": evidence,
            "tasks": [{k: task[k] for k in fields} for task in (a, b)],
            "comparison": pair, "limit": "Operator attestations only. No causal inference."}


if __name__ == "__main__":
    try:
        print(json.dumps(reconcile(json.load(sys.stdin)), sort_keys=True))
    except (ValueError, KeyError, TypeError, RecursionError):
        sys.exit("Pilot evidence incomplete or inconsistent")
