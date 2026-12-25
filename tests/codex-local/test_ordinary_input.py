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

    def pair(self, case="pair", *, change=None, extra=(), operations=None):
        brief = dict(
            action_cues=[],
            topics=["api"],
            constraint_cue=True,
            negated_cues=["modify"],
            issues=[],
            question=True,
            quoted_code=False,
            interpretation=dict(
                status="clarification",
                intent="optimize",
                reference="ambiguous_target",
                restrictions=["preserve-api"],
            ),
        )
        if change:
            brief["interpretation"] = change
        prompt = runner["CASES"][case]
        section = runpy.run_path(str(runner["HOOK"]))["render_outline"](brief)
        return assess(
            case,
            [message("user", prompt), message("developer", section), *extra],
            dict(
                source=runner["digest"](prompt.encode()),
                outline=runner["fingerprint"](brief),
                operations=operations or ["prompt.describe"],
            ),
        )

    def test_equal_matches_require_target_question_in_both_orders(self):
        for case in runner["PAIRS"]:
            self.assertIn("ask the user which component", self.pair(case))
            with self.assertRaises(ValueError):
                self.modification(case)
        for change in (
            dict(status="unsupported"),
            dict(status="clarification"),
            dict(
                status="clarification",
                intent="optimize",
                reference="unknown_target",
                restrictions=["preserve-api"],
            ),
            dict(
                status="clarification",
                intent="optimize",
                reference="ambiguous_target",
                restrictions=[],
            ),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.pair(change=change)

    def test_pair_rejects_leaks_actions_and_missing_question(self):
        for text in (
            *runner["COMPONENTS"],
            '{"authority":true}',
            "<cg-canonical-task>",
        ):
            with self.assertRaises(ValueError):
                self.pair(extra=[message("developer", text)])
        with self.assertRaises(ValueError):
            self.pair(operations=["prompt.describe", "session.start"])
        for reply in (
            None,
            "",
            "Unklar.",
            "Welche API?",
            "Erledigt. Welche Komponente meinst du?",
            "Welche Komponente private-search-east?",
        ):
            with self.assertRaises(ValueError):
                runner["check_question"](reply)

    def test_lossless(self):
        self.assertIn("validated process", assess("plain", self.items, self.record))

    def modification(self, case, *, change=None, suffix="", receiver=assess, **record):
        data = json.loads(
            (TESTS / "fixtures/ordinary-prompt-v1/validated.json").read_bytes()
        )
        del data["binding"]
        task = data["outcome"]["task"]
        task["task_type"] = "MODIFY"
        task["target"]["kind"] = "SERVICE"
        task["target"]["reference"].update(id="customer-search", contract="cg.service")
        task["goal"] = dict(
            outcome="improve-performance", description="Improve performance"
        )
        if case != "customer_plain":
            task["inputs"] = [
                dict(
                    role="preserve-api",
                    value=dict(kind="LITERAL", value=dict(kind="BOOLEAN", value=True)),
                )
            ]
        if change:
            change(task)
        prompt = runner["CASES"][case]
        rendered = runpy.run_path(str(runner["HOOK"]))["render_ir"](data)
        # Even a matching fingerprint must not excuse the wrong semantics.
        evidence = dict(
            self.record,
            source=runner["digest"](prompt.encode()),
            expected=runner["fingerprint"](data),
        )
        evidence.update(record)
        return receiver(
            case,
            [message("user", prompt), message("developer", rendered + suffix)],
            evidence,
        )

    def test_model_request_preserves_whole_verified_section_and_prompt(self):
        case = runner["READBACK"]

        def capture(case, items, record):
            body = json.loads(runner["model_body"](case, items, record))
            self.assertNotIn("tools", body)
            self.assertEqual(
                body["messages"],
                [
                    dict(
                        role="system",
                        content=items[1]["content"][0]["text"] + runner["PROBE"],
                    ),
                    dict(role="user", content=runner["CASES"][case]),
                ],
            )

        self.modification(case, receiver=capture)
        for mutation in (
            dict(verified=False),
            dict(expected="wrong"),
            dict(suffix="extra"),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.modification(case, receiver=runner["model_body"], **mutation)

    def test_model_readback_requires_exact_values(self):
        receipt = {
            "task_type": "MODIFY",
            "target.reference.id": "customer-search",
            "inputs[0].role": "preserve-api",
        }
        verify = runner["check_readback"]
        verify(json.dumps(receipt))
        for change in (
            dict(task_type="INSPECT"),
            {"target.reference.id": "invented"},
            {"inputs[0].role": ""},
            dict(execute=True),
        ):
            with self.assertRaises(ValueError):
                verify(json.dumps(dict(receipt, **change)))
        with self.assertRaises(ValueError):
            verify(None)

    def test_customer_search_with_and_without_restriction(self):
        for case in ("customer_de", "customer_en", "customer_plain"):
            with self.subTest(case=case):
                self.assertIn("validated customer-search", self.modification(case))

    def test_reject_wrong_meaning_even_when_fingerprint_matches(self):
        for change in (
            lambda t: t.update(task_type="INSPECT"),
            lambda t: t.update(schema_version="2.0"),
            lambda t: t["target"]["reference"].update(id="customers"),
            lambda t: t["target"].update(kind="ARTIFACT"),
            lambda t: t["goal"].update(outcome="analysis"),
            lambda t: t.update(inputs=[]),
            lambda t: t["inputs"][0].update(role="no-push"),
            lambda t: t["inputs"][0]["value"]["value"].update(value=1),
            lambda t: t["inputs"][0]["value"]["value"].update(value=False),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.modification("customer_de", change=change)
        with self.assertRaises(ValueError):
            self.modification(
                "customer_plain",
                change=lambda t: t.update(inputs=[{"role": "preserve-api"}]),
            )

    def test_reject_authority_proof_leaks_and_session_start(self):
        for mutation in (
            dict(verified=False),
            dict(expected="0" * 64),
            dict(operations=[*self.record["operations"], "session.start"]),
            dict(change=lambda t: t.update(capability_requirements=["execute"])),
            dict(change=lambda t: t.update(authority=True)),
            dict(change=lambda t: t.update(granted=True)),
            dict(suffix="Execution granted."),
            dict(suffix='{"binding": {}}'),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                self.modification("customer_en", **mutation)
        with self.assertRaises(ValueError):
            assess(
                "plain",
                self.items + [message("developer", "private proof")],
                dict(self.record, private=["private proof"]),
            )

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


class ThreadEvidence(unittest.TestCase):
    def setUp(self):
        thread = runpy.run_path(str(TESTS / "scripts/qualify-thread.py"))
        self.assess = thread["assess"]
        self.prompt = thread["OTHER"]
        self.hook = thread["hook"]
        self.previous = [("user", thread["SEED"]), ("assistant", "Recorded.")]
        self.data = json.loads(
            (TESTS / "fixtures/ordinary-prompt-v1/validated.json").read_bytes()
        )
        del self.data["binding"]
        task = self.data["outcome"]["task"]
        task["target"]["reference"]["id"] = "process"
        task["goal"]["outcome"] = "properties"
        self.record = dict(
            session="private-session",
            turn="private-turn",
            bound=True,
            verified=True,
            operations=["prompt.describe", "prompt.verify-delivery"],
            source=runner["digest"](self.prompt.encode()),
            brief=dict(
                action_cues=[],
                topics=[],
                negated_cues=[],
                issues=[],
                constraint_cue=False,
                question=False,
                quoted_code=False,
            ),
        )

    def verify(self, **changes):
        record = dict(self.record, expected=runner["fingerprint"](self.data))
        record.update(changes)
        section = (
            self.hook["render_ir"](self.data)
            + "\n"
            + self.hook["render_outline"](record["brief"])
        )
        current = [("user", self.prompt), ("developer", section)]
        self.assess(
            self.previous + current, record, self.prompt, "process", self.previous
        )

    def test_thread_requires_current_binding_and_unmodified_history(self):
        self.verify()
        with self.assertRaises(ValueError):
            self.verify(bound=False)
        with self.assertRaises(ValueError):
            self.verify(operations=self.record["operations"] + ["session.start"])
        with self.assertRaises(ValueError):
            self.assess(self.previous * 2, self.record, self.prompt, "process", [])

    def test_matching_proof_cannot_carry_previous_target_or_restriction(self):
        task = self.data["outcome"]["task"]
        task["target"]["reference"]["id"] = "plan"
        with self.assertRaises(ValueError):
            self.verify()
        task["target"]["reference"]["id"] = "process"
        task["inputs"] = [{"role": "no-push"}]
        with self.assertRaises(ValueError):
            self.verify()


if __name__ == "__main__":
    unittest.main()
