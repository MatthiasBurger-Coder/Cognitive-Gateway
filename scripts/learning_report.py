"""Descriptive QA report over private, already authorized sanitized inputs."""
import hashlib
import json
import statistics
import sys
from collections import defaultdict
from datetime import date

from transfer_pilot import comparison, count, reference, require


DEFINITIONS = {
    "recurrence": "same failure within seven days per fully followed repair",
    "reuse": "attributed decision change per eligible task with known effect",
    "first_pass": "first verification passed per task with known result",
    "repair_minutes": "median minutes from failure to verified repair",
    "rework": "additional distinct attempts per completed task",
    "tokens": "input and output totals per complete task population",
    "reviews": "independent labels per reviewed task and recommendation",
}


def rate(values):
    known = [v for v in values if v is not None]
    require(all(type(v) is bool for v in known))
    return dict(numerator=sum(known), denominator=len(known),
                unknown=len(values) - len(known),
                rate=sum(known) / len(known) if known else None)


def measures(rows):
    repairs, recurring, reuse, rework, usage = [], [], [], [], []
    unresolved = eligible = completed = 0
    reviews = {}
    for row in rows:
        if row["eligible"] is True:
            reuse.append(row.get("changed"))
        if row["completed"] is True:
            completed += 1
            if row.get("attempts") is not None:
                attempts = {reference(a) for a in row["attempts"]}
                require(attempts)
                rework.append(len(attempts) - 1)
        if row.get("failure") is not None:
            start = count(row["failure"])
            if row.get("repair") is None:
                unresolved += 1
            else:
                eligible += 1
                end = count(row["repair"])
                require(end >= start)
                repairs.append((end - start) / 60)
                full = count(row.get("observed_until", end)) >= end + 7 * 86400
                recurring.append(row.get("recurrence") if full else None)
        if all(row.get(key) is not None for key in ("input", "output")):
            usage.append((count(row["input"]), count(row["output"])))
        for item in row["presentations"]:
            key = row["task"], reference(item["recommendation"])
            reference(item["presentation"])
            reviews.setdefault(key, set())
            review = item.get("review")
            if review and review["independent"] is True:
                reference(review["evidence"])
                labels = tuple(review[k] for k in ("harmful", "misleading", "unnecessary"))
                require(all(type(v) is bool for v in labels))
                reviews[key].add(None if review["disputed"] is not False else labels)
    reviewed = [next(iter(v)) for v in reviews.values() if len(v) == 1 and None not in v]
    adverse = {k: rate([labels[i] for labels in reviewed])
               for i, k in enumerate(("harmful", "misleading", "unnecessary"))}
    adverse["overlap"] = sum(sum(labels) > 1 for labels in reviewed) if reviewed else None
    adverse["coverage"] = rate([len(v) == 1 and None not in v for v in reviews.values()])
    return dict(tasks=len(rows), first_pass=rate([r.get("first_pass") for r in rows]),
                reuse=rate(reuse), recurrence=rate(recurring),
                repair_minutes=dict(median=statistics.median(repairs) if repairs else None,
                                    verified=eligible, unresolved=unresolved),
                rework=dict(mean=statistics.mean(rework) if rework else None,
                            known=len(rework), unknown=completed - len(rework)),
                tokens=dict(known=len(usage), unknown=len(rows) - len(usage),
                            input=sum(x for x, _ in usage) if usage else None,
                            output=sum(y for _, y in usage) if usage else None),
                reviews=adverse)


def digest(manifest):
    return hashlib.sha256(json.dumps(manifest, sort_keys=True).encode()).hexdigest()


def report(data, frozen):
    manifest = data["manifest"]
    if manifest["version"] == "solver-comparison/v1":
        return solver_report(data, frozen)
    require(digest(manifest) == frozen and manifest["version"] == "learning-v1")
    start = date.fromisoformat(manifest["start"])
    cohort = {reference(t) for t in manifest["cohort"]}
    groups = defaultdict(list)
    tasks, outcomes = {}, {}
    excluded = set()
    for row in data["tasks"]:
        task = reference(row["task"])
        if task not in cohort or not 0 <= (date.fromisoformat(row["date"]) - start).days < 30:
            excluded.add(task)
            continue
        outcome = reference(row["outcome"])
        require(outcomes.setdefault(outcome, task) == task)
        require(row["client"] in ("pi", "codex"))
        require(all(type(row[k]) is bool for k in ("eligible", "completed")))
        if task in tasks:
            require(tasks[task] == row)
            continue
        tasks[task] = row
        groups[row["client"], reference(row["class"])].append(row)
    samples = {}
    unmatched = set()
    for pair in data["pairs"]:
        key = reference(pair["frozen_inputs"])
        try:
            sample = comparison(pair)
        except (KeyError, ValueError, TypeError):
            unmatched.add(key)
            continue
        require(samples.setdefault(key, sample) == sample)
    require(not unmatched.intersection(samples))
    return dict(version="learning-v1", frozen=frozen, start=start.isoformat(), days=30,
                population=len(cohort), missing=len(cohort - tasks.keys()),
                excluded=len(excluded), definitions=DEFINITIONS,
                groups=[dict(client=c, task_class=k, **measures(groups[c, k]))
                        for c, k in sorted(groups)],
                comparisons=[samples[k] for k in sorted(samples)], unmatched=len(unmatched),
                limit="Descriptive only. No causal inference or extrapolation.")


def solver_totals(rows):
    """Rows are ordered attempt lists for individual matched tasks."""
    attempts = [a for row in rows for a in row]
    latency = sorted(sum(a["latency_ms"] for a in row) for row in rows)
    verified = sum(row[-1]["verified"] for row in rows)
    unknown = sum(a["cost_micros"] is None for a in attempts)
    cost = sum(a["cost_micros"] or 0 for a in attempts)
    incomplete = sum(None in (a["input"], a["output"]) for a in attempts)
    return dict(tasks=len(rows), attempts=len(attempts), verified=verified,
                success=verified / len(rows) if rows else None,
                p95_ms=latency[(95 * len(rows) - 1) // 100] if rows else None,
                missing_prices=unknown, missing_usage=incomplete,
                input=None if incomplete else sum(a["input"] for a in attempts),
                output=None if incomplete else sum(a["output"] for a in attempts),
                total_micros=None if unknown or not rows else cost,
                cost_per_verified=None if unknown or not verified else cost / verified)


def solver_report(data, frozen):
    """One pre-registered versioned task class. Only the binding may vary."""
    m = data["manifest"]
    require(m["version"] == "solver-comparison/v1" and digest(m) == frozen)
    start, end = count(m["start_utc"]), count(m["end_utc"])
    require(start < end and m["client"] in ("pi", "codex"))
    pins = ("scope", "class_version", "revision", "tools", "grants", "budget",
            "client_version", "profile", "pricing")
    controls = {k: reference(m[k]) for k in pins}
    arms = [reference(m[k]) for k in ("incumbent", "candidate")]
    cohort = {reference(key): reference(value) for key, value in m["cohort"].items()}
    require(cohort and arms[0] != arms[1])
    seen, attempts = {}, defaultdict(dict)
    excluded, blocked = set(), set()
    for row in data["attempts"]:
        key, task, solver = map(reference, (row["id"], row["task"], row["solver"]))
        if key in seen:
            require(seen[key] == row)
            continue
        seen[key] = row
        if (task not in cohort or solver not in arms or row["client"] != m["client"]
                or reference(row["inputs"]) != cohort[task]
                or any(row[k] != value for k, value in controls.items())
                or not start <= count(row["utc"]) < end):
            excluded.add(key)
            continue
        if row["privacy_ok"] is not True or row["budget_ok"] is not True:
            blocked.add(task)
        require(type(row["verified"]) is bool)
        if row["verified"]:
            reference(row["verification"])
        count(row["latency_ms"])
        for field in ("input", "output", "cost_micros"):
            if row[field] is not None:
                count(row[field])
        ordinal = count(row["ordinal"])
        group = attempts[task, solver]
        require(ordinal in (1, 2) and ordinal not in group)
        group[ordinal] = row

    matched = []
    for task in sorted(cohort):
        pair = []
        for arm in arms:
            by_number = attempts[task, arm]
            ordered = [by_number[k] for k in sorted(by_number)]
            if not ordered or 1 not in by_number or ordered[-1]["terminal"] is not True:
                break
            require(all(a["terminal"] is False and not a["verified"] for a in ordered[:-1]))
            pair.append(ordered)
        if len(pair) == 2:
            matched.append(pair)
    old, new = [solver_totals([p[i] for p in matched]) for i in range(2)]
    complete = (len(matched) >= 20 and len(matched) == len(cohort)
                and not excluded and not blocked and all(
                    a["verified"] and not a["missing_usage"] and not a["missing_prices"]
                    for a in (old, new)))
    # Compare exact integer products, independently of display rounding.
    eligible = (complete and new["verified"] >= old["verified"]
                and new["p95_ms"] <= old["p95_ms"]
                and new["total_micros"] * old["verified"] < old["total_micros"] * new["verified"])
    proposal = None
    if eligible:
        proposal = dict(version="solver-adjustment/v1", previous=m["profile"],
                        candidate=arms[1], manifest=frozen,
                        observations=digest([seen[k] for k in sorted(seen)]))
    return dict(version=m["version"], frozen=frozen, population=len(cohort),
                matched=len(matched), unmatched=len(cohort)-len(matched),
                excluded=len(excluded), regressions=len(blocked),
                incumbent=old, candidate=new, proposal=proposal)




if __name__ == "__main__":
    try:
        print(json.dumps(report(json.load(sys.stdin), sys.argv[1]), sort_keys=True))
    except (ValueError, KeyError, TypeError, IndexError, RecursionError, OverflowError):
        sys.exit("Invalid manifest or observations")
