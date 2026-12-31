# Learning report

Before enrollment, QA must agree on the task cohort, class codes, UTC
start date and learning-v1 definitions. Store the manifest and the result
of `learning_report.digest(manifest)` independently. The digest covers
Python's default JSON serialization with sorted keys. Do not recalculate
the expected value from incoming observations.

Run `python3 -B scripts/learning_report.py "$FROZEN" < sanitized.json`
offline. Use the [fixture](../tests/scripts/test_learning_report.py) as
the input schema. Use scoped 64-digit lowercase hexadecimal references.
This tool consumes authorized summaries only. It never enrolls a task.

Supply one final row per task using the #485 outcome ID. Replayed identical
rows collapse. Reject conflicting rows at reconciliation. Report first
verification and known decision effects separately. For completed tasks
list all distinct attempt IDs including the first. Record Unix seconds
for the first failure, verified repair and end of follow-up. Supply the
same-failure label for the first seven days after repair. Later failures
are outside this measure. Enroll over 30 UTC days starting at midnight.
Complete follow-up even for repairs after the enrollment window.

Join #585 presentation references within each task to recommendation IDs.
Only supply independently verified, evidence-backed label sets. Multiple
labels can apply. Conflicting and disputed sets remain unknown. Dismissal
does not establish harm or success. Group by client and task class.
Null means unavailable. An empty group list means no eligible samples.
Include both token counts or neither. Report totals over complete tasks.

Pass [pilot comparisons](transfer-pilot.md) separately in pairs, using
a unique frozen input ID for each pair. The control never joins the
learning cohort. Retain unfavorable signed differences. No enrollment,
disclosure permission or causal conclusion follows from this report.

## Solver comparisons

Use the same offline command with the `solver-comparison/v1` manifest in
[solver_data](../tests/scripts/test_learning_report.py). Freeze one versioned
task class per manifest. Use Unix seconds in UTC with an exclusive end time.
Bind scope, revision, client version, tools, grants, budget, price schedule,
current profile and the two solver identities before collecting observations.
Each cohort entry binds a task to its frozen input digest. Only compare runs
that differ in the solver binding. Retain the identity of each distinct
attempt through retries and duplicate delivery.

Supply sanitized, authorized observations with independent verification
references. Report latency in milliseconds and cost in millionths of the
same currency. Unknown cost or usage must be null. A task includes the
cost and latency of its failed attempts. Read unmatched and excluded counts
alongside the paired totals. Missing prices or zero verified tasks leave
cost per verified task undefined.

The report emits a review proposal only for a complete population of at
least twenty pairs with strictly lower cost per verified task, no worse
success or nearest-rank p95 latency and no privacy or budget regression.
It cannot activate a profile. Independent review and reproduction of the
frozen report must precede any operator decision.
