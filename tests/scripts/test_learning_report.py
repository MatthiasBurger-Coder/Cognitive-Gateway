import unittest

from test_transfer_pilot import fixture
from learning_report import digest, report


def data():
    tasks = [dict(task=f"{i:064x}", outcome=f"{i+5:064x}", client="pi",
                  date="2026-03-30", eligible=True, completed=True,
                  first_pass=value, presentations=[], **{"class": "a" * 64})
             for i, value in enumerate((True, False, False, True, None))]
    manifest = dict(version="learning-v1", start="2026-03-01",
                    cohort=[t["task"] for t in tasks])
    return dict(manifest=manifest, tasks=tasks, pairs=[])


def run(record):
    return report(record, digest(record["manifest"]))


class Learning(unittest.TestCase):
    def test_population(self):
        record = data()
        row = record["tasks"][0]
        record["tasks"].append(row)
        row.update(input=0, output=0, attempts=["1" * 64, "1" * 64, "2" * 64],
                   changed=True, failure=100, repair=220, observed_until=605020,
                   recurrence=False)
        group = run(record)["groups"][0]
        self.assertEqual(group["first_pass"], dict(rate=.5, numerator=2, denominator=4, unknown=1))
        self.assertEqual(group["tokens"], dict(input=0, output=0, known=1, unknown=4))
        self.assertEqual(group["reuse"]["rate"], 1)
        self.assertEqual(group["rework"]["mean"], 1)
        self.assertEqual(group["repair_minutes"]["median"], 2)
        self.assertEqual(group["recurrence"]["rate"], 0)
        row["observed_until"] -= 1
        self.assertIsNone(run(record)["groups"][0]["recurrence"]["rate"])

    def test_labels(self):
        record = data()
        items = record["tasks"][0]["presentations"]
        self.assertIsNone(run(record)["groups"][0]["reviews"]["coverage"]["rate"])
        for i in range(4):
            items.append(dict(recommendation=f"{i:064x}", presentation=f"{i+4:064x}"))
        reviews = run(record)["groups"][0]["reviews"]
        self.assertEqual(reviews["coverage"]["rate"], 0)
        self.assertIsNone(reviews["harmful"]["rate"])
        for i in (0, 1):
            items[i]["review"] = dict(independent=True, evidence="e" * 64, disputed=False,
                                      harmful=i == 0, misleading=i == 0, unnecessary=i == 1)
        items.append(items[1])
        result = run(record)
        reviews = result["groups"][0]["reviews"]
        for key in ("harmful", "misleading", "unnecessary", "coverage"):
            self.assertEqual(reviews[key]["rate"], .5)
        self.assertEqual(reviews["overlap"], 1)
        record["tasks"].reverse()
        items.reverse()
        self.assertEqual(result, run(record))
        items[0]["review"]["disputed"] = True
        self.assertEqual(run(record)["groups"][0]["reviews"]["coverage"]["rate"], .25)

    def test_pair(self):
        record = data()
        pair = fixture()["pair"]
        record["pairs"] = [pair, pair]
        self.assertEqual(run(record)["comparisons"][0]["rework"], [1, 2, 1])
        pair["assisted"]["model"] = "b" * 64
        self.assertEqual(run(record)["unmatched"], 1)

    def test_absence_and_window(self):
        record = data()
        frozen = digest(record["manifest"])
        self.assertIsNone(run(record)["groups"][0]["tokens"]["input"])
        for row in record["tasks"]:
            row["date"] = "2026-03-31"
        self.assertEqual(run(record)["excluded"], 5)
        record["tasks"] = []
        self.assertEqual(run(record)["missing"], 5)
        self.assertEqual(run(record)["groups"], [])
        record["manifest"]["start"] = "2026-03-02"
        with self.assertRaises(ValueError):
            report(record, frozen)


def solver_data(size=20):
    def ref(i):
        return f"{i:064x}"
    controls = {k: ref(i + 1) for i, k in enumerate((
        "scope", "class_version", "revision", "tools", "grants", "budget",
        "client_version", "profile", "pricing"))}
    manifest = dict(controls, version="solver-comparison/v1", start_utc=1, end_utc=3,
                    client="pi", incumbent=ref(10), candidate=ref(11),
                    cohort={ref(i+20): ref(i+100) for i in range(size)})
    rows = []
    for task, inputs in manifest["cohort"].items():
        for arm, price in (("incumbent", 5), ("candidate", 2)):
            rows.append(dict(controls, client="pi", task=task, inputs=inputs, utc=2,
                             solver=manifest[arm], id=ref(200+len(rows)), ordinal=1,
                             budget_ok=True, privacy_ok=True, terminal=True, verified=True,
                             verification=ref(300+len(rows)), latency_ms=20,
                             input=12, output=8, cost_micros=price))
    return dict(manifest=manifest, attempts=rows)


class SolverComparison(unittest.TestCase):
    def test_strict_threshold_and_order_independent_replay(self):
        self.assertIsNone(run(solver_data(19))["proposal"])
        sample = solver_data()
        expected = run(sample)
        self.assertIsNotNone(expected["proposal"])
        sample["attempts"].reverse()
        sample["attempts"].append(sample["attempts"][0].copy())
        self.assertEqual(expected, run(sample))
        for row in sample["attempts"]:
            row["cost_micros"] = 5
        self.assertIsNone(run(sample)["proposal"])

    def test_failure_costs_and_unknown_prices(self):
        sample = solver_data(2)
        a = sample["attempts"][1]
        a.update(verified=False, cost_micros=3, terminal=False)
        sample["attempts"].append(dict(a, id="f"*64, ordinal=2, terminal=True,
                                       cost_micros=5))
        result = run(sample)["candidate"]
        self.assertEqual((result["attempts"], result["verified"], result["p95_ms"]), (3, 1, 40))
        self.assertEqual(result["cost_per_verified"], 10)
        a["cost_micros"] = None
        self.assertIsNone(run(sample)["candidate"]["cost_per_verified"])
        a["cost_micros"] = 3
        sample["attempts"][3]["verified"] = False
        self.assertIsNone(run(sample)["candidate"]["cost_per_verified"])

    def test_exclusions_and_regressions_withhold_proposal(self):
        for key, value in (("privacy_ok", False), ("budget_ok", False), ("verified", False),
                           ("input", None), ("cost_micros", None), ("grants", "f"*64),
                           ("utc", 3), ("terminal", False)):
            sample = solver_data()
            sample["attempts"][1][key] = value
            self.assertIsNone(run(sample)["proposal"], key)
        sample = solver_data()
        sample["attempts"][1]["latency_ms"] = 21
        self.assertEqual(run(sample)["candidate"]["p95_ms"], 20)
        sample["attempts"][3]["latency_ms"] = 21
        self.assertIsNone(run(sample)["proposal"])
        sample["attempts"].append(dict(sample["attempts"][0], input=999))
        with self.assertRaises(ValueError):
            run(sample)




if __name__ == "__main__":
    unittest.main()
