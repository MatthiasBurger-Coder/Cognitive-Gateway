"""Synthetic #451 examples. These oracles inspect fixtures, never grant admission."""

import base64
import json
import unittest
from concurrent.futures import ThreadPoolExecutor
from threading import Barrier
from unittest.mock import Mock
from dataclasses import dataclass, replace
from enum import Enum
from hashlib import sha256


class Proof(Enum):
    CONNECTOR = "post-effect"
    ARTIFACT = "artifact"
    FAILURE = "negative-verdict"
    CORRECTION = "approval"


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


def fixture(kind, ref, issuer, subject):
    digest = sha256(f"{ref}/{subject}".encode()).hexdigest()
    return Receipt(KEY, kind, ref, digest, "verified", issuer, subject)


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
        self.assertEqual(correction.source.subject, first.source.reference)
        check_proposals([first, correction], [failure, approval])
        with self.assertRaises(ValueError):
            check_proposals([correction], [failure, approval])

    def test_operational_states_are_never_receipt_types(self):
        for state in ("ack", "failed", "timeout", "unknown", "cancelled",
                      "already-satisfied", "unapproved-correction", "log-error"):
            with self.subTest(state=state), self.assertRaises(ValueError):
                Proof(state)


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



# F3 / #598 at ebb81bf. See docs/epic-14-session-reflection.md, R2 and C1.
# #384/#385/#389 own pre-serialization allowlisting, #394 the hostile corpus.
# #386 owns trusted correlation, #391 instrumentation and #392 recovery.
# #390 separates mandatory audit from optional diagnostics and original proof.
# #395 needs a real trace. These examples exercise no installed sink or UI.
SINKS = ("log", "trace", "console", "error")
SAFE_EVENTS = {
    "pending": b'{"status":"pending"}',
    "no-change": b'{"status":"no-change"}',
}


def check_diagnostics(outputs):
    """Check one sink for one attempt, allowing silence on optional failure."""
    if len(outputs) > 1 or any(data not in SAFE_EVENTS.values() for data in outputs):
        raise ValueError("unexpected diagnostic payload")


@dataclass(frozen=True)
class Session:
    terminal: Terminal
    response: bytes
    evidence_digest: str
    dispatches: int
    authority: tuple[str, ...]


def observe(session, result, source, sinks, event, *, authorized=True, audit_ok=True,
            encode=json.dumps):
    """Synthetic R2 projection. Correlate by trusted terminal outside the wire payload."""
    if not authorized or not audit_ok or source.terminal != session.terminal:
        return session, None
    if result in ("disabled", "denied"):
        return session, None
    if result == "lost-ack":
        return session, ("unresolved",)
    if result == "staged":
        review = ("pending", source.reference)
    elif result == "unavailable-before-write":
        review = ("no-change",)
    else:
        raise ValueError("unknown fixture case")
    status = review[0]
    if event == {"status": status}:
        payload = encode({"status": status}, separators=(",", ":")).encode()
        for name in SINKS:
            try:
                sinks[name](payload)
            except OSError:
                continue
    return session, review


class PrivacyContract(unittest.TestCase):
    def setUp(self):
        self.source = SOURCES[0][0]
        self.session = Session(KEY, b"committed", self.source.digest, 1, ("inspect",))
        self.sinks = {name: Mock() for name in SINKS}

    def test_one_attempt_cannot_report_conflicting_statuses(self):
        with self.assertRaises(ValueError):
            check_diagnostics([b'{"status":"pending"}', b'{"status":"no-change"}'])

    def test_r2_review_and_diagnostics_against_disabled(self):
        baseline, review = observe(
            self.session, "disabled", self.source, self.sinks, {"status": "pending"})
        self.assertEqual((baseline, review), (self.session, None))
        for sink in self.sinks.values():
            sink.assert_not_called()
        for result, authorized, expected, wire in (
            ("staged", True, ("pending", "receipt-a"), b'{"status":"pending"}'),
            ("unavailable-before-write", True, ("no-change",), b'{"status":"no-change"}'),
            ("lost-ack", True, ("unresolved",), None),
            ("denied", True, None, None),
            ("staged", False, None, None),
        ):
            with self.subTest(result=result, authorized=authorized):
                sinks = {name: Mock() for name in SINKS}
                event = json.loads(wire) if wire else {"status": "pending"}
                actual = observe(self.session, result, self.source, sinks, event,
                                 authorized=authorized)
                self.assertEqual(actual, (baseline, expected))
                for sink in sinks.values():
                    if wire:
                        sink.assert_called_once_with(wire)
                    else:
                        sink.assert_not_called()
                    check_diagnostics([call.args[0] for call in sink.call_args_list])

    def test_missing_mandatory_audit_blocks_even_with_a_pending_diagnostic(self):
        actual = observe(self.session, "staged", self.source, self.sinks,
                         {"status": "pending"}, audit_ok=False)
        self.assertEqual(actual, (self.session, None))
        for sink in self.sinks.values():
            sink.assert_not_called()

    def test_outage_cannot_change_review_or_forward_exception_text(self):
        for name in SINKS:
            with self.subTest(outage=name):
                sinks = {key: Mock() for key in SINKS}
                sinks[name].side_effect = OSError("synthetic-451")
                actual = observe(self.session, "staged", self.source, sinks, {"status": "pending"})
                self.assertEqual(actual, (self.session, ("pending", "receipt-a")))
                for sink in sinks.values():
                    sink.assert_called_once_with(b'{"status":"pending"}')

    def test_concurrent_scopes_reject_substituted_source(self):
        other = replace(KEY, owner="owner-b", scope="scope-b", session="session-b")
        peer = replace(self.source, terminal=other, reference="receipt-b")
        rendezvous = Barrier(2, timeout=5)

        def project(local, foreign, result, status, expected):
            session = replace(self.session, terminal=local.terminal)
            # Each request owns its sink bindings. No raw terminal crosses the port.
            sinks = {name: Mock() for name in SINKS}
            event = {"status": status}
            rendezvous.wait()
            self.assertEqual(observe(session, result, foreign, sinks, event), (session, None))
            self.assertEqual(observe(session, result, local, sinks, event), (session, expected))
            for sink in sinks.values():
                sink.assert_called_once_with(SAFE_EVENTS[status])

        with ThreadPoolExecutor(max_workers=2) as pool:
            first = pool.submit(project, self.source, peer, "staged", "pending",
                                ("pending", "receipt-a"))
            second = pool.submit(project, peer, self.source, "unavailable-before-write",
                                 "no-change", ("no-change",))
            first.result()
            second.result()

    def test_any_unapproved_field_or_value_fails_the_output_oracle(self):
        canary = "synthetic-451"
        values = [canary, {"nested": [canary]}, "first\n" + canary, "Δ" + canary,
                  base64.b64encode(canary.encode()).decode(), canary * 8192,
                  "scope-b", "foreign-session"]
        for index, value in enumerate(values):
            with self.subTest(fixture=index):
                for event in ({"status": "pending", "detail": value}, {"status": value}):
                    encoder = Mock()
                    actual = observe(self.session, "staged", self.source, self.sinks, event,
                                     encode=encoder)
                    self.assertEqual(actual, (self.session, ("pending", "receipt-a")))
                    encoder.assert_not_called()
                    for sink in self.sinks.values():
                        sink.assert_not_called()
                    raw = json.dumps(event, separators=(",", ":")).encode()
                    with self.assertRaises(ValueError):
                        check_diagnostics([raw])
