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


def _binding(task):
    require(count(task["issue"]) and count(task["pr"]))
    return {key: task[key] for key in ("issue", "pr", "revision", "session", "owner", "scope")}


def _assess(record):
    require(record["version"] == "transfer-check-v1")
    a, b = record["source"], record["target"]
    reasons = []
    for task in (a, b):
        require(count(task["issue"]) and count(task["pr"]))
        reference(task["revision"])
        require(isinstance(task["paths"], list))
        for path in task["paths"]:
            reference(path)
        for key in ("session", "owner", "scope", "constraints"):
            if task.get(key) is None:
                reasons.append("missing_" + key)
            else:
                reference(task[key])
    if len(b["paths"]) != 1 or b["paths"][0] not in a["paths"]:
        reasons.append("module_mismatch")
    if any(a.get(k) != b.get(k) for k in ("owner", "scope", "constraints")):
        reasons.append("context_mismatch")
    if any(a.get(k) is not None and a[k] == b.get(k) for k in ("issue", "pr", "session")):
        reasons.append("same_task_or_session")
    if record.get("provenance") != "inspect-experience":
        reasons.append("unsupported_origin")
    if reasons:
        return dict(status="blocked", reasons=sorted(set(reasons)))

    pilot = record.get("pilot")
    link = record.get("consultation")
    if pilot is not None:
        result = reconcile(pilot)
        require(_binding(a) == _binding(pilot["source"]))
        require(_binding(b) == _binding(pilot["target"]))
    if link is not None:
        require(_binding(link["source"]) == _binding(a))
        require(_binding(link["target"]) == _binding(b))
        require(link["module"] == b["paths"][0] and link["constraints"] == b["constraints"])
        for key in ("lesson", "retrieval", "decision", "assisted", "applied"):
            reference(link[key])
    if pilot is None or link is None:
        return dict(status="awaiting_evidence", reasons=[
            name for name in ("pilot", "consultation") if record.get(name) is None])
    require(link["lesson"] == result["lesson"])
    require(link["retrieval"] == result["proof"]["retrieval"])
    require(link["decision"] == result["proof"]["decision"])
    require(link["assisted"] == result["comparison"]["retrieval"])
    require(link["applied"] == result["comparison"]["assisted"]["decision"])
    if not result["comparison"]["changed"]:
        return dict(status="blocked", reasons=["unchanged_decision"])
    return dict(status="attestations_consistent", reasons=[])


def assess(record):
    """Compare scoped references offline. No status grants approval or proves reuse."""
    try:
        return _assess(record)
    except (ValueError, KeyError, TypeError, AttributeError, RecursionError):
        return dict(status="blocked", reasons=["inconsistent_evidence"])


if __name__ == "__main__":
    try:
        require(sys.argv[1:] in ([], ["--assess"]))
        operation = assess if sys.argv[1:] else reconcile
        print(json.dumps(operation(json.load(sys.stdin)), sort_keys=True))
    except (ValueError, KeyError, TypeError, RecursionError):
        sys.exit("Pilot evidence incomplete or inconsistent")
