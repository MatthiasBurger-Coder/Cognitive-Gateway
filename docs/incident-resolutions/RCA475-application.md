# RCA475 — Application coverage on the EPIC-15 integration revision

## G1 through G2 · Reproduction and diagnosis

At 38ce21b7aa6216238a66ab788c42841033addc59 the Linux
[Application job](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/52213392952/job/161462316533)
failed the CG-03 registry CLI coverage gate. In artifact 18019741116,
`cg11-coverage.json` reports 24,560 of 26,554 lines (92.49%). At 95%
the minimum was 25,227. The shortfall was 667 lines.

* E1. In `27.log` lines 414–420 the database tests passed, including
  erasure, without any of the three erasure phases. The database module
  covered 96 of 108 lines. A database outage does not explain the gap.
* E2. The gate in `tests/scripts/quality-gates.json` ran Cargo tests without
  activating the optional erasure and status probes in
  `session_store_development_tests.rs`. The feedback Python suite ran
  separately from this measurement. The erasure inventory, erasure and
  feedback modules covered 0/184, 12/159 and 38/254 lines respectively.
* E3. In the same report cg-turn, cg-edit, cg-verify-development, cg-feedback
  and cg-learning-data covered zero lines out of 77, 46, 45, 11 and 11.
  Building the binaries did not exercise their protocols. The gate already
  required 95% at e7787a5. Neither threshold drift nor rounding explains it.

## G3 through G5 · Decision

Independent implementation, architecture and quality reviews compared
A (execute the omitted scenarios in the measured Cargo run) and B (run
them separately and merge matching instrumented profiles). Scores use
elimination, fit, prevention, maintenance, testability, effort and rollback
with weights 30/20/15/15/10/5/5.

| Reviewer | A | B | Decision |
|---|---|---|---|
| Implementation | 5544545 (93) | 4332324 (63) | Approve A |
| Architecture | 5544545 (93) | 3332324 (57) | Approve A |
| Quality | 5544545 (93) | 4332324 (63) | Approve A |

A directly exercises E2 and E3 with the existing isolated host, assertions
and report. B needs additional build identity, profile transport and merge
checks. Architecture rated that residual risk higher. Lower thresholds and
file exclusions leave both causes intact and were rejected.

Implementation challenged binary provenance. Use Cargo paths and check the
resulting file counts. Quality challenged silent skips. Require disposable
host inputs, both feedback workflows and erasure phase evidence.
Architecture challenged environment leakage. Keep instrumentation inside
tests and preserve production launcher isolation. No outstanding objection.

First activate the isolated fixture and sibling commands, then exercise the
line protocols and pin the gate wiring. Roll back by reverting the test and
gate changes together. No production or database migration is involved.

## G6 through G7 · Verification

The six changed test and gate files produced the same Git tree
`ef14b7738c1095b99b1b63558c57ee217b8f928e` in the primary checkout and
the clean Linux clone before adding this record. The first complete run
passed within the five-attempt repair budget. No production files changed.

* R1. Execute the CG-03 registry CLI coverage gate command from
  `tests/scripts/quality-gates.json` in a fresh target directory with Docker,
  disposable PostgreSQL, Rust 1.101.0 and cargo-llvm-cov 0.9.1. On WSL
  Ubuntu the report measured 25,281/26,554 (95.206%), up 721 lines.
  The SHA-256 of the local `cg11-coverage.json` was
  `1d37009411cf7a7362127ef09fbd0d57e7de77269eb1eac55a4b235d780df9a7`.
* R2. The log confirmed interrupt, resume and restore, both Python feedback
  cases, five consultation tests and the invalid operator arguments test.
  The inventory, erasure and feedback modules reached 167/184, 151/159
  and 246/254. In E3 order the binaries reached 76/77, 43/46, 44/45,
  11/11 and 11/11. Those eight paths account for 699 additional lines.
* R3. `python3 tests/scripts/check-cli-coverage.py --self-test` and the
  same checker against the report passed all five file thresholds.
  The four tests in `tests/architecture/test_model_adapters.py`,
  `cargo fmt --all --check` and
  `cargo clippy -p gateway-daemon --all-targets --locked -- -D warnings`
  passed. The project verifier was unavailable, so native tools ran.
  A separate Rust 1.98.0 run measured 26,351/27,458 and was excluded
  from the before/after comparison because the executable line counts differ.

Implementation, architecture and quality accepted R1–R3. G1–G7 passed
for this local coverage incident. **CLOSED** for this scope only.
The original aggregate failed and RC1 derived HARD-07 from that result
in `tests/scripts/rc1.py`. Hosted checks on a new revision, installed
clients, pilot outcomes and the measurement period remain separate EPIC-15
requirements. Reuse this diagnosis only for matching subprocess coverage gaps.
