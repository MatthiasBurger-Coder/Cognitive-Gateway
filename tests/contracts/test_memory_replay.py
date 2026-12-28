"""R4 fixture. Replay a bounded journal, without claiming durable accounting."""

import unittest


def reconcile(events, limit):
    """Measure one resource and one pinned scope/fingerprint window."""
    if type(limit) is not int or limit < 0:
        raise ValueError("unknown limit")
    spent = 0
    pending = {}
    settled = set()
    for action, operation, units in events:
        if not operation or type(units) is not int or units < 0:
            raise ValueError("unknown usage")
        if action == "reserve":
            if operation in settled or operation in pending:
                raise ValueError("repeat reservation")
            if spent + sum(pending.values()) + units > limit:
                raise ValueError("exhausted")
            pending[operation] = units
        elif action == "settle":
            if units > pending.get(operation, -1):
                raise ValueError("unreconciled settlement")
            spent += units
            settled.add(operation)
            del pending[operation]
        else:
            raise ValueError("unknown action")
    return spent, pending


def current_sessions(deliveries, eligible):
    return {session for session in deliveries if eligible.get(session) is True}


class ReplayContract(unittest.TestCase):
    def test_missing_accounting_stops_work(self):
        for units in (None, True, -1):
            with self.subTest(units=units), self.assertRaises(ValueError):
                reconcile([("reserve", "first", units)], 3)
        with self.assertRaisesRegex(ValueError, "unknown limit"):
            reconcile([], None)

    def test_restart_rebuilds_charges_and_holds_outstanding_work(self):
        journal = [("reserve", "first", 3), ("settle", "first", 2),
                   ("reserve", "last", 1)]
        self.assertEqual(reconcile(journal, 3), (2, {"last": 1}))
        for extra in [("reserve", "late", 1), ("settle", "last", None),
                      ("settle", "first", 1), ("reserve", "last", 1)]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                reconcile(journal + [extra], 3)
        reply = ("settle", "last", 1)
        self.assertEqual(reconcile(journal + [reply], 3), (3, {}))
        with self.assertRaisesRegex(ValueError, "unreconciled"):
            reconcile(journal + [reply, reply], 3)
        with self.assertRaisesRegex(ValueError, "exhausted"):
            reconcile(journal + [reply, ("reserve", "extra", 1)], 3)

    def test_count_only_distinct_current_sessions_in_the_pinned_window(self):
        # Resolve eligibility at read time, even for an earlier successful delivery.
        deliveries = ["a", "a", "b", "withdrawn", "unverified"]
        eligible = {"a": True, "b": True, "withdrawn": False}
        self.assertEqual(current_sessions(deliveries, eligible), {"a", "b"})
        eligible["a"] = False
        self.assertEqual(current_sessions(deliveries, eligible), {"b"})
