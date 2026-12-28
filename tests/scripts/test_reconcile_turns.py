import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from reconcile_turns import CASES, EXCLUDED, FAULTS, REQUIRED, reconcile


def sample():
    ledger, events = [], []

    def add(mode, case, after=None):
        i = len(ledger) + 1
        start = i * 10
        turn = f"{i:064x}"
        row = dict(turn=turn, binding=f"{i + 1000:064x}", case=case, mode=mode,
                   submitted=start, deadline=start + 8)
        ledger.append(row)
        if case in EXCLUDED:
            return turn
        event = dict(turn=turn, binding=row["binding"], decision=start + 2)
        events.append(event)
        if case not in {"disabled", "over_limit"}:
            event["dispatch"] = start + 1
        if case in FAULTS:
            event.update(status="stop", reason=case, stop=start + 3)
        else:
            row["marker"] = f"{i + 2000:064x}"
            event.update(status="hit", marker=row["marker"], delivery=start + 3, solver=start + 4)
            if after:
                row["after"] = after
        return turn

    for mode in sorted(REQUIRED):
        for case in sorted(CASES - FAULTS - {"recovery"}):
            add(mode, case)
        for case in sorted(FAULTS):
            add(mode, "recovery", add(mode, case))
    return ledger, events


class Reconcile(unittest.TestCase):
    def test_complete_recovery(self):
        ledger, events = sample()
        result = reconcile(ledger, events)
        self.assertTrue(result["reconciled"])
        self.assertEqual(result["counts"]["blocked"], len(REQUIRED) * len(FAULTS))
        self.assertEqual(result["counts"]["excluded"], len(REQUIRED) * len(EXCLUDED))

    def test_missing_duplicate_late_leak_and_excluded(self):
        ledger, events = sample()
        for bad in (events[1:], events + events[:1],
                    [dict(events[0], solver=999)] + events[1:],
                    [dict(events[0], marker=events[1]["marker"])] + events[1:],
                    events + [dict(events[0], turn=next(r["turn"] for r in ledger
                                                       if r["case"] == "opt_out"))]):
            self.assertFalse(reconcile(ledger, bad)["reconciled"])
        self.assertFalse(reconcile(ledger[1:], events[1:])["reconciled"])

    def test_no_match_and_degradation_are_not_assistance(self):
        ledger, events = sample()
        for event, status in zip(events, ("no_match", "optional_unavailable")):
            row = next(r for r in ledger if r["turn"] == event["turn"])
            row.pop("marker")
            row["policy"] = "advisory"
            event.pop("marker")
            event.update(status=status, warned=True)
        result = reconcile(ledger, events)
        self.assertEqual(result["counts"]["no_match"], 1)
        self.assertEqual(result["counts"]["degraded"], 1)
        events[1]["warned"] = False
        self.assertFalse(reconcile(ledger, events)["reconciled"])

    def test_unknown_content_rejected(self):
        ledger, events = sample()
        events[0]["prompt"] = "forbidden"
        with self.assertRaises(ValueError):
            reconcile(ledger, events)


if __name__ == "__main__":
    unittest.main()
