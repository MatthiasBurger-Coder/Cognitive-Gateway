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


if __name__ == "__main__":
    unittest.main()
