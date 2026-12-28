import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from transfer_pilot import reconcile


def fixture():
    keys = ("freeze", "pre_edit", "patch_review", "verification", "capture",
            "curation", "restart", "revalidation", "retrieval", "decision")
    ref = "a" * 64
    arm = dict.fromkeys(("task", "revision", "build", "model", "tools", "budget",
                         "prompt", "decision", "direct_reads", "run"), ref)
    arm.update(client="codex", context=False, rework=1, seconds=100)
    pair = dict(authorization=ref, isolation=ref, frozen_inputs=ref,
                control_exposed=False, control_learning=False, control=arm,
                assisted=dict(arm, context=True, retrieval=ref, run="b" * 64,
                              decision="c" * 64, rework=2, seconds=90))
    task = dict(owner=ref, session=ref, checkout=ref, revision=ref,
                admission=ref, call=ref, issue=1, pr=2, client="pi")
    return dict(version="pilot-v1", pair=pair, denial=ref, opt_out=ref,
                ongoing=ref, owner_denial=ref, stale_denial=ref,
                source=dict(task, actor=ref, verifier="b" * 64, lesson=ref,
                            verifier_checkout="c" * 64, checkouts_current=True, pr_open=True),
                target=dict(task, issue=3, pr=4, client="codex", session="b" * 64,
                            checkout="d" * 64, task=ref, retrieved=ref, applied=ref),
                timeline={key: dict(sequence=i, proof=f"{i:064x}") for i, key in enumerate(keys)})


class Transfer(unittest.TestCase):
    def test_signed_deltas_and_missing_usage(self):
        data = fixture()
        data["source"]["private"] = "excluded"
        result = reconcile(data)
        self.assertNotIn("excluded", str(result))
        sample = result["comparison"]
        self.assertEqual(sample["rework"], [1, 2, 1])
        self.assertEqual(sample["seconds"], [100, 90, -10])
        self.assertEqual(sample["tokens"], [None] * 3)
        self.assertTrue(sample["changed"])

    def test_ineligible_transfer(self):
        for section, key, value in (
            ("source", "pr_open", False), ("source", "checkouts_current", False),
            ("target", "owner", "e" * 64), ("target", "applied", "f" * 64),
            ("target", "client", "pi"), ("pair", "authorization", None),
            ("pair", "control_learning", True), ("pair", "control_exposed", True),
        ):
            data = fixture()
            data[section][key] = value
            with self.assertRaises(ValueError):
                reconcile(data)

    def test_control_mismatch(self):
        for field in ("model", "revision", "tools", "budget", "prompt", "build"):
            data = fixture()
            data["pair"]["control"][field] = "e" * 64
            with self.assertRaises(ValueError):
                reconcile(data)

    def test_restart_must_precede_retrieval(self):
        data = fixture()
        data["timeline"]["restart"]["sequence"] = 99
        with self.assertRaises(ValueError):
            reconcile(data)


if __name__ == "__main__":
    unittest.main()
