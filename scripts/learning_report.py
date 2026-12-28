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


if __name__ == "__main__":
    try:
        print(json.dumps(report(json.load(sys.stdin), sys.argv[1]), sort_keys=True))
    except (ValueError, KeyError, TypeError, IndexError, RecursionError, OverflowError):
        sys.exit("Invalid manifest or observations")
