"""Cross-check an independent synthetic host ledger against receiver observations."""
import json
import re
import sys
from collections import Counter


REQUIRED = {
    ("codex", "0.180.0", host, "exec") for host in ("windows", "wsl", "compose")
} | {
    ("pi", "1.10.0", host, mode)
    for host in ("windows", "wsl", "compose")
    for mode in ("interactive", "queued", "print")
}
RESULTS = {"hit": "delivered", "no_match": "no_match",
           "optional_unavailable": "degraded", "stop": "blocked"}
CASES = {"question", "repeat", "edit", "restart", "switch", "concurrent",
         "opt_out", "tool", "retry", "denied", "timeout", "over_limit",
         "dispatch_failure", "disabled", "recovery"}
EXCLUDED = {"opt_out", "tool", "retry"}
FAULTS = {"denied", "timeout", "over_limit", "dispatch_failure", "disabled"}


def check(condition):
    if not condition:
        raise ValueError("invalid observation")


def opaque(value):
    check(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value))
    return value


def sequence(value):
    check(type(value) is int and value >= 0)
    return value


def reconcile(ledger, observations):
    counts = Counter(dict.fromkeys(["attempted", "excluded", "invalid", "unexpected",
                                    *RESULTS.values()], 0))
    seen, markers, bindings = set(), set(), set()
    records, cases, failed = {}, {}, {}
    for item in observations:
        check(set(item) <= {"turn", "binding", "status", "reason", "dispatch", "decision",
                            "delivery", "solver", "marker", "stop", "warned"})
        turn = opaque(item["turn"])
        records.setdefault(turn, []).append(item)
    for entry in ledger:
        check(set(entry) <= {"turn", "binding", "case", "mode", "submitted", "deadline",
                             "marker", "policy", "after"})
        turn = opaque(entry["turn"])
        check(turn not in seen)
        seen.add(turn)
        mode = tuple(entry["mode"])
        check(mode in REQUIRED and entry["case"] in CASES)
        case = entry["case"]
        events = records.pop(turn, [])
        try:
            if case in EXCLUDED:
                counts["excluded"] += 1
                check(not events)
            else:
                check(len(events) == 1)
                event = events[0]
                check(opaque(event["binding"]) == opaque(entry["binding"]))
                check(event["binding"] not in bindings)
                bindings.add(event["binding"])
                start, deadline = sequence(entry["submitted"]), sequence(entry["deadline"])
                check(start < deadline)
                outcome = RESULTS[event["status"]]
                if case in FAULTS:
                    check(outcome == "blocked" and event["reason"] == case)
                else:
                    check(outcome != "blocked" and ("marker" in entry) == (outcome == "delivered"))
                if case in {"disabled", "over_limit"}:
                    check("dispatch" not in event)
                    dispatch = start
                else:
                    dispatch = sequence(event["dispatch"])
                    check(start < dispatch <= deadline)
                    counts["attempted"] += 1
                decision = sequence(event["decision"])
                check(dispatch < decision)
                if outcome == "blocked":
                    check(not {"solver", "delivery", "marker"}.intersection(event))
                    check(decision < sequence(event["stop"]))
                    failed[turn] = (mode, event["stop"])
                else:
                    check("stop" not in event)
                    check(decision < sequence(event["delivery"]) < sequence(event["solver"]) <= deadline)
                    if outcome == "delivered":
                        marker = opaque(entry["marker"])
                        check(marker not in markers and marker == opaque(event["marker"]))
                        markers.add(marker)
                    else:
                        check("marker" not in event)
                        if outcome == "degraded":
                            check(entry["policy"] == "advisory" and event["warned"] is True)
                    if case == "recovery":
                        previous_mode, stopped = failed[entry["after"]]
                        check(previous_mode == mode and stopped < start and outcome == "delivered")
                        del failed[entry["after"]]
                counts[outcome] += 1
            cases.setdefault(mode, set()).add(case)
        except (KeyError, TypeError, ValueError):
            counts["invalid"] += 1
    counts["unexpected"] = sum(map(len, records.values()))
    missing = [{"mode": mode, "cases": sorted(CASES - cases.get(mode, set()))}
               for mode in sorted(REQUIRED) if cases.get(mode) != CASES]
    return dict(submissions=len(seen), counts=dict(counts), missing=missing,
                unrecovered=len(failed),
                reconciled=not (missing or failed or counts["invalid"] or counts["unexpected"]))


if __name__ == "__main__":
    try:
        with open(sys.argv[1], encoding="utf-8") as source:
            result = reconcile(json.load(source), json.load(sys.stdin))
        print(json.dumps(result, sort_keys=True))
        sys.exit(0 if result["reconciled"] else 1)
    except (OSError, KeyError, ValueError, TypeError, IndexError, RecursionError):
        sys.exit("Invalid or missing sanitized observations")
