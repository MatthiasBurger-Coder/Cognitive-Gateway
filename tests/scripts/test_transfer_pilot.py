import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from transfer_pilot import assess, reconcile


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


def assessment():
    pilot = fixture()
    a, b = pilot["source"], pilot["target"]
    a["revision"] = "d" * 64
    a["scope"] = b["scope"] = "1" * 64

    def binding(task):
        return {key: task[key] for key in ("issue", "pr", "revision", "session", "owner", "scope")}

    source = dict(binding(a), paths=["e" * 64], constraints="f" * 64)
    target = dict(binding(b), paths=["e" * 64], constraints="f" * 64)
    link = dict(module="e" * 64, constraints="f" * 64, source=binding(a), target=binding(b),
                lesson=a["lesson"], retrieval=pilot["timeline"]["retrieval"]["proof"],
                decision=pilot["timeline"]["decision"]["proof"],
                assisted=pilot["pair"]["assisted"]["retrieval"],
                applied=pilot["pair"]["assisted"]["decision"])
    return dict(version="transfer-check-v1", source=source, target=target,
                provenance="inspect-experience", pilot=pilot, consultation=link)


class Assessment(unittest.TestCase):
    def test_partial_and_complete(self):
        data = assessment()
        self.assertEqual(assess(data)["status"], "attestations_consistent")
        del data["consultation"]
        self.assertEqual(assess(data)["status"], "awaiting_evidence")
        del data["pilot"]
        self.assertEqual(assess(data)["status"], "awaiting_evidence")

    def test_original_pair_and_manual_controls(self):
        for origin in ("project_fact", "manual"):
            data = assessment()
            data["provenance"] = origin
            data["target"].update(paths=["0" * 64], session=None)
            report = assess(data)
            self.assertEqual(report["status"], "blocked")
            self.assertTrue({"module_mismatch", "missing_session", "unsupported_origin"}
                            <= set(report["reasons"]))
            self.assertNotIn("0" * 64, str(report))

    def test_mutations_fail_closed(self):
        for section, field, value in (
            ("source", "owner", "0" * 64), ("target", "session", "a" * 64),
            ("source", "constraints", "0" * 64), ("target", "revision", "0" * 64),
            ("target", "paths", ["e" * 64, "f" * 64]), ("source", "paths", []),
            ("target", "issue", True), ("target", "pr", 17),
            ("source", "scope", "2" * 64), ("target", "constraints", None),
        ):
            with self.subTest(section=section, field=field):
                data = assessment()
                data[section][field] = value
                self.assertEqual(assess(data)["status"], "blocked")
        for key in assessment()["consultation"]:
            with self.subTest(link=key):
                data = assessment()
                data["consultation"][key] = "0" * 64
                self.assertEqual(assess(data)["status"], "blocked")
        data = assessment()
        data["pilot"]["target"]["applied"] = "0" * 64
        self.assertEqual(assess(data)["status"], "blocked")

    def test_swapped_stale_and_unchanged(self):
        data = assessment()
        link = data["consultation"]
        link["source"], link["target"] = link["target"], link["source"]
        self.assertEqual(assess(data)["status"], "blocked")
        data = assessment()
        data["pilot"]["source"]["checkouts_current"] = False
        self.assertEqual(assess(data)["status"], "blocked")
        data = assessment()
        pair = data["pilot"]["pair"]
        pair["control"]["decision"] = pair["assisted"]["decision"]
        self.assertEqual(assess(data)["reasons"], ["unchanged_decision"])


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
