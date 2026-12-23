"""Mutations of the receiver evidence, independent of Codex or a model."""

import copy
import json
from pathlib import Path
import runpy
import unittest

TESTS = Path(__file__).resolve().parents[1]
runner = runpy.run_path(str(TESTS / "scripts/qualify-ordinary-input.py"))
assess = runner["assess"]


def message(role, text):
    return {"type": "message", "role": role, "content": [{"text": text}]}


class ReceiverEvidence(unittest.TestCase):
    def setUp(self):
        data = json.loads(
            (TESTS / "fixtures/ordinary-prompt-v1/validated.json").read_bytes()
        )
        del data["binding"]
        data["outcome"]["task"]["target"]["reference"]["id"] = "process"
        prompt = runner["CASES"]["plain"]
        self.record = dict(
            source=runner["digest"](prompt.encode()),
            verified=True,
            expected=runner["fingerprint"](data),
            operations=["prompt.describe", "prompt.verify-delivery"],
        )
        self.items = [
            message("user", prompt),
            message(
                "developer",
                "<cg-canonical-task>" + json.dumps(data) + "</cg-canonical-task>",
            ),
        ]

    def test_lossless(self):
        self.assertIn("validated process", assess("plain", self.items, self.record))

    def test_reject_tampering(self):
        for old, new in (
            ("OUTPUT_SCHEMA_VALID", "OTHER"),
            ('"version"', '"version":"1.0","version"'),
            ("process", "rules"),
            ("1.0", "1.1"),
        ):
            items = copy.deepcopy(self.items)
            part = items[-1]["content"][0]
            part["text"] = part["text"].replace(old, new, 1)
            with self.assertRaises(ValueError):
                assess("plain", items, self.record)

    def test_require_proof_original_and_no_action_or_prior_turn(self):
        for items in [
            self.items[1:],
            self.items * 2,
            self.items + [{"type": "function_call"}],
            self.items + [message("user", runner["CASES"]["de"])],
            self.items + [message("developer", "Copy: " + runner["CASES"]["plain"])],
            self.items + [message("assistant", self.items[1]["content"][0]["text"])],
        ]:
            with self.assertRaises(ValueError):
                assess("plain", items, self.record)
        with self.assertRaises(ValueError):
            assess("plain", self.items, dict(self.record, verified=False))

    def test_no_task_on_failure(self):
        prompt = runner["CASES"]["question"]
        data = {
            "version": "1.0",
            "outcome": {"status": "unsupported", "reason": "unsupported_intent"},
        }
        record = dict(
            source=runner["digest"](prompt.encode()), operations=["prompt.describe"]
        )

        def result():
            return assess(
                "question",
                [
                    message("user", prompt),
                    message(
                        "developer",
                        "<cg-canonical-task>"
                        + json.dumps(data)
                        + "</cg-canonical-task>",
                    ),
                ],
                record,
            )

        self.assertEqual(result(), "unsupported unsupported_intent")
        data["outcome"]["task"] = {}
        with self.assertRaises(ValueError):
            result()

    def test_require_injected_fault_and_specific_reason(self):
        record = dict(self.record, operations=["prompt.describe"])
        text = '<cg-canonical-task>{"version":"1.0","outcome":{"status":"rejected","reason":"binding_mismatch"}}</cg-canonical-task>'
        items = [self.items[0], message("developer", text)]
        for case in ("stale", "replay"):
            with self.assertRaises(ValueError):
                assess(case, items, record)
            self.assertEqual(
                assess(case, items, dict(record, injected=True)),
                "rejected binding_mismatch",
            )
        with self.assertRaises(ValueError):
            assess("outage", items, dict(record, injected=True))

    def test_large_input_requires_omission_before_worker(self):
        prompt = runner["CASES"]["large_input"]
        record = dict(source=runner["digest"](prompt.encode()), operations=[])
        items = [message("user", prompt)]
        self.assertEqual(assess("large_input", items, record), "omitted")
        with self.assertRaises(ValueError):
            assess("large_input", items + self.items[1:], record)
        with self.assertRaises(ValueError):
            assess("large_input", items, dict(record, operations=["prompt.describe"]))


if __name__ == "__main__":
    unittest.main()
