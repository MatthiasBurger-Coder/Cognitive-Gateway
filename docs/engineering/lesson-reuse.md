# Reuse a reviewed test choice

The [#483](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/483)
pilot covers one authorized development run A and a different issue B in
the same project. It is off by default. Advice grants no permission to run
a check or change repository policy. The two-success
[pattern threshold](../experience-patterns.md) and offline exclusion of
session records still apply.

## Review A

Follow [independent review](../governed-memory.md#review-captured-experience).
Before signing a new development `Validate` statement the reviewer can
add a `lesson` field. Replace the illustrative values below with evidence
from the [verified assignment](development-verification.md).

```json
{
  "lesson": {
    "module": "crates/gateway-mini/src/lib.rs",
    "constraints_digest": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "test": "quality (application)",
    "checks": [1, 2, 3]
  }
}
```

Choose one exact changed file. Use the first verified CI job name and all
three check IDs in assignment order. Compute the digest with
`project_snapshot.digest(constraints)` from the scripts directory on the
ordered list of constraint strings. The reviewer attests to applicability.
CI establishes the checks and paths. The signed target binds the original
run, evidence, scope, revision and policy. Existing validations stay silent.
Changing their signed content cannot upgrade them.

## Consult before editing B

In the private admission set `sessions.experience_review.recall` to
`true`. Keep A's review and verification-only profile available.
In the private [Pi or Codex edit profile](../edit-consultation.md)
set `issue` to B's number such as `#483`, use the one matching target
and add a `recall` object with A's session ID, the numeric GitHub
repository ID and the independently pinned development policy digest.

```json
{
  "recall": {
    "session": "second",
    "repository": 11,
    "policy": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
  }
}
```

Use the trusted `cg-local` installed beside `cg-mcp`. Each consultation
reopens `inspect-experience` under the same admission and principal,
including on a cached turn. A dispute or another current validation with
the same file and constraint digest suppresses advice. Resolve competing
reviews through curation. Restart the turn after a changed or withdrawn
lesson. Remove the profile's `recall` field to disable lookup and start
a fresh turn. Disable the admission flag to stop projecting lessons.

## Evidence

From the repository root on Linux with Docker and a trusted build directory,
run the following focused checks.

```sh
cargo build --locked -p gateway-daemon --bin cg-local --bin cg-mcp --bin cg-edit
python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_development_review_conflict_restart_and_supersession
CG_EDIT_BIN="${CARGO_TARGET_DIR:-$PWD/target}/debug" python3 -B tests/scripts/test_edit_consultation.py
```

The PostgreSQL fixture uses synthetic GitHub responses. The bridge suite
substitutes the operator response and supplies synthetic decisions.
For installed evidence record [separate receipts](advisory-receipts.md)
for Pi and Codex with the candidate SHA, versions and authorized observations.

| Case | Independent observation required |
| --- | --- |
| TST-483-1 | Restart with only A eligible and zero pattern candidates. Compare B's advice with the signed choice, run, scope, validation, checks and reason for selection. |
| TST-483-2 | Pin B's checkout, requirements, model and prompt. Compare separate runs with recall disabled and enabled. Require an independently observed plan adding the exact job and citing A's lesson ID. |
| EX-483-N | Use the same test plan in both runs. Count presentation only, even when B cites A. |
| TST-483-3 | Change only one constraint. Also exercise unrelated, pending, expired, disputed and revoked sources. Require silence, including after revocation with identical inputs. Resolve a dispute, restart and verify only the survivor appears. |

Use [compare_decisions](../../tests/scripts/lesson_reuse.py) after checking
the restart and decision records independently. Verify identical repository
policy, admission and profiles except for the recall toggle. The helper
excludes turn and profile digests because they change between trials.
It cannot establish the authenticity of its inputs or installed adoption.
