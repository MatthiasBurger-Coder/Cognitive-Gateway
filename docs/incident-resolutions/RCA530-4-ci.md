# RCA530-4 · Ordinary profile regression in CI

[Issue #530](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/530)
requires a real failure, a reviewed repair and a subsequent change in a
development decision. This change addresses the CI prerequisite only.

## Evidence and decision

At base `ebb81bfcf88bf03e4f7d9c1f4a0bab8847cb52a0`, application jobs
[162010321664](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/52377830141/job/162010321664)
and [162010348646](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/52377838063/job/162010348646)
had an aggregate quality gate. Neither job reported the profile regression
as a separate step. Both draft commits have the same parent. They cannot
represent a failure and its descendant repair.

The [checkout verifier](../../crates/gateway-daemon/src/development.rs)
requires the same workflow blob at base and head. The
[repair procedure](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/e5a21549bc3041f9806efa82fa97a41fd513d28d/docs/engineering/development-verification.md#link-a-reviewed-repair)
also requires the same first job and a unique completed step on both
revisions. Integrate the workflow before collecting either outcome.

Architecture, engineering and QA independently proposed a dedicated check.
All three vetoed a file-existence guard because deleting the test would
silently skip it. The permanent test adds a small fixture and a stable
method name to maintain. Revert the test and workflow together for rollback.

## Operator checks

Use `quality (application)` as the test job. Its step
`Verify ordinary profile admission and source pins` has UTF-8 SHA-256
`045b524bc9df6022df239563168b921b13f965e2e077c526c963449884d81609`.
Verify this name and the [workflow](../../.github/workflows/rust.yml)
independently before using any receipt. Review the
[test](../../tests/codex-local/test_profile_regression.py) and the actual
failure. The name alone cannot establish what ran.

The baseline checks how the ordinary installer binds admission bytes and
the enrolled digest to the source, alias and task target. It makes no
claim about on-disk freshness. For a relevant incident, extend the same
method with the reproducer, then preserve it across the fix. Reject a
missing test, failed import, skip or unrelated failure as evidence of the
defect. Journal the failure while that head is current. Check both histories
and repeat on the descendant repair. A different failure needs its own
reviewed test.

Run from the root with Python 3.11 or later.

```sh
python3 -B -m unittest discover -s tests/codex-local -p test_profile_regression.py -v
```

Local checks exercised the exact step in an isolated copy. The baseline
and restored code passed. Substituting either digest failed the assertion.
A missing module, renamed method, skip, expected failure and early successful
interpreter exit all failed the step. These negative controls are synthetic.
Verified live receipts, independent curation, retrieval and the comparison
on task B remain open.
