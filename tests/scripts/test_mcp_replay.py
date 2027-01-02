"""Negative controls for the replay checker. No process or effect qualification."""
import sys
import unittest
from copy import deepcopy
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from qualify_mcp_replay import check_spans


class ReplayControls(unittest.TestCase):
    def setUp(self):
        context = dict(instance=1, request=2, attempt=3)
        start = dict(context=context, sequence=1, span=1, parent=None,
                     operation="delivery", elapsed_us=None, outcome=None)
        self.request = dict(context=context, incomplete=False, duplicate=False, conflict=False,
                            first_failure=2, events=[start, dict(start, sequence=2,
                                                              elapsed_us=5, outcome="denied")])

    def test_denial_cannot_be_replaced_by_a_return_or_damaged_terminal(self):
        check_spans(self.request, "delivery", "denied")
        for change in (dict(outcome="returned"), dict(outcome="unknown"), dict(span=4),
                       dict(context={}), dict(sequence=3), dict(parent=1), dict(elapsed_us=None)):
            with self.subTest(change=change):
                request = deepcopy(self.request)
                request["events"][1].update(change)
                with self.assertRaises(ValueError):
                    check_spans(request, "delivery", "denied")

    def test_missing_duplicate_and_conflicting_records_block_replay(self):
        for change in (dict(events=[]), dict(first_failure=None), dict(duplicate=True),
                       dict(incomplete=True), dict(conflict=True)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_spans(self.request | change, "delivery", "denied")

    def test_handle_cannot_start_as_a_second_root_after_delivery(self):
        events = self.request["events"]
        second = [dict(row, operation="handle", span=3, sequence=row["sequence"] + 2)
                  for row in events]
        with self.assertRaises(ValueError):
            check_spans(self.request | dict(events=events + second), "delivery handle", "denied")

    def test_correct_order_cannot_hide_a_handle_bypassing_its_worker(self):
        start, end = self.request["events"]
        events = [
            start,
            dict(start, operation="worker", span=2, sequence=2, parent=1),
            dict(end, operation="worker", span=2, sequence=3, parent=1),
            dict(start, operation="handle", span=4, sequence=4, parent=1),
            dict(end, operation="handle", span=4, sequence=5, parent=1),
            dict(end, sequence=6),
        ]
        with self.assertRaises(ValueError):
            check_spans(self.request | dict(events=events, first_failure=3),
                        "delivery worker handle", "denied")
