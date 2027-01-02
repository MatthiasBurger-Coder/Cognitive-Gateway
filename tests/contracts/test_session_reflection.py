"""Synthetic #451 examples. These oracles inspect fixtures, never grant admission."""

import base64
import json
import unittest
from dataclasses import astuple, dataclass, replace
from enum import Enum
from hashlib import sha256


class Proof(Enum):
    CONNECTOR = "post-effect"
    ARTIFACT = "artifact"
    FAILURE = "negative-verdict"
    CORRECTION = "approval"


class Disposition(Enum):
    DEFER = "deferred"
    REJECT = "rejected"


@dataclass(frozen=True)
class Terminal:
    owner: str
    scope: str
    session: str
    run: str
    revision: int


@dataclass(frozen=True)
class Receipt:
    terminal: Terminal
    kind: Proof
    reference: str
    digest: str
    validation: str
    issuer: str
    subject: str


KEY = Terminal("owner-a", "scope-a", "session-a", "run-a", 7)


def receipt_digest(receipt):
    fields = (astuple(receipt.terminal), receipt.kind.value, receipt.reference,
              receipt.validation, receipt.issuer, receipt.subject)
    return sha256(json.dumps(fields, separators=(",", ":")).encode()).hexdigest()


def fixture(kind, ref, issuer, subject):
    receipt = Receipt(KEY, kind, ref, "", "verified", issuer, subject)
    return replace(receipt, digest=receipt_digest(receipt))


# The tuples stand in for independently resolved records in the future service.
# The correction identifies an earlier finding, with no implied outcome label.
SOURCES = (
    (fixture(Proof.CONNECTOR, "receipt-a", "goal-verifier", "after-a"), "SUCCESS"),
    (fixture(Proof.ARTIFACT, "receipt-b", "artifact-verifier", "artifact-b"), "SUCCESS"),
    (fixture(Proof.FAILURE, "receipt-c", "goal-verifier", "attempt-c"), "FAILURE"),
    (fixture(Proof.CORRECTION, "approval-d", "curator", "receipt-c"), None),
)


@dataclass(frozen=True)
class Proposal:
    key: tuple[Terminal, str]
    source: Receipt
    outcome: str | None
    state: str = "pending"


def check_proposals(proposals, sources):
    """Compare delivered rows to trusted fixtures, including replay cardinality."""
    expected = {(r.terminal, r.reference): (r, label) for r, label in sources}
    for row in proposals:
        if row.state != "pending" or expected.pop(row.key, None) != (row.source, row.outcome):
            raise ValueError("unexpected, repeated or mislabeled admission")
    if expected:
        raise ValueError("missing admission")


@dataclass(frozen=True)
class LateApproval:
    receipt: Receipt
    finding_digest: str


def check_corrected_failure(proposals, approval, retained):
    """Resolve the approved finding from a separate synthetic journal snapshot."""
    receipt = approval.receipt
    key = (receipt.terminal, receipt.subject)
    finding = retained.get(key)
    if (receipt.kind is not Proof.CORRECTION or receipt.validation != "verified"
            or receipt.digest != receipt_digest(receipt)
            or finding is None or finding.kind is not Proof.FAILURE
            or finding.validation != "verified"
            or (finding.terminal, finding.reference) != key
            or finding.digest != receipt_digest(finding)
            or finding.digest != approval.finding_digest):
        raise ValueError("approved failure unavailable or changed")
    check_proposals(proposals, [(finding, "FAILURE"), (receipt, None)])


def check_without_receipt(state, disposition, proposals):
    """Audit the decision and the absence of admissions before proof arrives."""
    expected = {
        "unknown": Disposition.DEFER,
        "ack": Disposition.REJECT,
        "timeout": Disposition.REJECT,
    }[state]
    if disposition is not expected:
        raise ValueError("wrong disposition for operational state")
    check_proposals(proposals, [])


class EvidenceContract(unittest.TestCase):
    def test_exact_binding_and_replay_identity(self):
        for source, label in SOURCES:
            proposal = Proposal((KEY, source.reference), source, label)
            expected = [(source, label)]
            with self.subTest(kind=source.kind):
                check_proposals([proposal], expected)
                for rows in ([], [proposal, proposal], [replace(proposal, state="validated")]):
                    with self.assertRaises(ValueError):
                        check_proposals(rows, expected)
                for field in ("owner", "scope", "session", "run", "revision"):
                    bad = replace(KEY, **{field: 6 if field == "revision" else "foreign"})
                    invalid = replace(proposal, key=(bad, source.reference))
                    with self.assertRaises(ValueError):
                        check_proposals([invalid], expected)
                for field in ("reference", "digest", "issuer", "subject", "validation"):
                    wrong = replace(source, **{field: "untrusted"})
                    invalid = replace(proposal, source=wrong)
                    with self.assertRaises(ValueError):
                        check_proposals([invalid], expected)
                if label != "SUCCESS":
                    invalid = replace(proposal, outcome="SUCCESS")
                    with self.assertRaises(ValueError):
                        check_proposals([invalid], expected)

    def test_late_approval_preserves_the_original_failure(self):
        failure, approval = SOURCES[2:]
        first = Proposal((KEY, "receipt-c"), failure[0], "FAILURE")
        correction = Proposal((KEY, "approval-d"), approval[0], None)
        binding = LateApproval(approval[0], failure[0].digest)
        retained = {first.key: first.source}
        check_corrected_failure([first, correction], binding, retained)
        with self.assertRaises(ValueError):
            check_corrected_failure([correction], binding, retained)

    def test_matching_proposals_cannot_replace_retained_evidence(self):
        finding, approval = (source for source, _ in SOURCES[2:])
        binding = LateApproval(approval, finding.digest)
        key = (KEY, finding.reference)
        correction = Proposal((KEY, approval.reference), approval, None)
        stale = replace(KEY, revision=KEY.revision - 1)
        cases = {
            "missing": {},
            "other revision": {(stale, finding.reference): replace(finding, terminal=stale)},
            "wrong terminal returned": {key: replace(finding, terminal=stale)},
            "withdrawn": {key: replace(finding, validation="withdrawn")},
            "other reference": {key: replace(finding, reference="receipt-x")},
            "changed issuer with original digest": {key: replace(finding, issuer="other")},
            "changed issuer with new digest": {
                key: fixture(finding.kind, finding.reference, "other", finding.subject)
            },
            "changed content": {key: fixture(Proof.FAILURE, finding.reference,
                                             finding.issuer, "attempt-x")},
        }
        for case, retained in cases.items():
            # Even a proposal matching the substituted record cannot change the approval.
            first = Proposal(key, retained.get(key, finding), "FAILURE")
            with self.subTest(case=case), self.assertRaises(ValueError):
                check_corrected_failure([first, correction], binding, retained)

    def test_operational_states_are_never_receipt_types(self):
        for state in ("ack", "failed", "timeout", "unknown", "cancelled",
                      "already-satisfied", "unapproved-correction", "log-error"):
            with self.subTest(state=state), self.assertRaises(ValueError):
                Proof(state)

    def test_unknown_defers_admission_until_reconciliation(self):
        for state in ("ack", "timeout"):
            with self.subTest(state=state):
                check_without_receipt(state, Disposition.REJECT, [])
                with self.assertRaises(ValueError):
                    check_without_receipt(state, Disposition.DEFER, [])

        check_without_receipt("unknown", Disposition.DEFER, [])
        with self.assertRaises(ValueError):
            check_without_receipt("unknown", Disposition.REJECT, [])

        # The same terminal can reconcile to either verified outcome.
        for receipt, label in (SOURCES[0], SOURCES[2]):
            with self.subTest(outcome=label):
                row = Proposal((KEY, receipt.reference), receipt, label)
                with self.assertRaises(ValueError):
                    check_without_receipt("unknown", Disposition.DEFER, [row])
                check_proposals([row], [(receipt, label)])


def check_usage(events, limit):
    """Audit one aggregate resource across process lifetimes in a synthetic trace."""
    spent = 0
    reservations = {}
    settled = set()
    for action, operation, units in events:
        if action == "restart":
            continue
        if type(units) is not int or units < 0:
            raise ValueError("unaccounted usage")
        if action == "reserve":
            if operation in settled or operation in reservations:
                raise ValueError("operation already charged")
            reservations[operation] = units
        elif action == "settle" and units <= reservations.get(operation, -1):
            del reservations[operation]
            settled.add(operation)
            spent += units
        else:
            raise ValueError("invalid settlement")
        if spent + sum(reservations.values()) > limit:
            raise ValueError("limit exceeded")
    return spent, reservations


class BudgetContract(unittest.TestCase):
    def test_restart_cannot_reset_consumption_or_release_an_uncertain_reservation(self):
        prefix = [("reserve", "first", 3), ("settle", "first", 2),
                  ("reserve", "second", 1), ("restart", "", None)]
        self.assertEqual(check_usage(prefix, 3), (2, {"second": 1}))
        self.assertEqual(check_usage(prefix + [("settle", "second", 1)], 3), (3, {}))
        for extra in [("reserve", "late-approval", 1), ("settle", "second", None),
                      ("settle", "first", 2), ("reserve", "second", 1)]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                check_usage(prefix + [extra], 3)


# Only a bounded code is allowed on optional diagnostic sinks in these examples.
# Review details and unresolved writes belong to a separate authorized view.
SAFE_EVENTS = {
    b'{"status":"pending"}', b'{"status":"no-change"}', b'{"status":"unresolved"}'
}


def check_diagnostics(outputs):
    for data in outputs:
        if data not in SAFE_EVENTS:
            raise ValueError("unexpected diagnostic payload")


class PrivacyContract(unittest.TestCase):
    def test_disabled_and_safe_outputs(self):
        check_diagnostics([])
        check_diagnostics(SAFE_EVENTS)

    def test_any_unapproved_field_or_value_fails_the_output_oracle(self):
        canary = "synthetic-451"
        values = [canary, {"nested": [canary]}, "first\n" + canary, "Δ" + canary,
                  base64.b64encode(canary.encode()).decode(), canary * 8192,
                  "scope-b", "foreign-session"]
        for index, value in enumerate(values):
            for sink in ("log", "trace", "console", "error"):
                with self.subTest(sink=sink, fixture=index):
                    for event in ({"status": "pending", "detail": value}, {"status": value}):
                        raw = json.dumps(event, separators=(",", ":")).encode()
                        with self.assertRaises(ValueError):
                            check_diagnostics([b'{"status":"pending"}', raw])
