# Advisory receipts for ordinary development

Apply the [root inspection rule](../../AGENTS.md) first. Explicit inspections
end at the hook boundary without tools, writes, sessions or delegation.
Only ordinary tasks use this section of the [work record](project-lifecycle.md#work-record).
[EPIC-15](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/475)
owns production, capture, curation and recovery (#478–#485). Consume existing
references only. This contract makes no claim about installed behavior.

## Before editing

The developer records one row per client and lookup. Start with the
[#477 pilot](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477)
or its #479 pre-edit receipt. Include client and version, issue, workspace
binding, files, constraints, tests, starting SHA, source digest, receipt ID
and sanitized evidence link, disposition, fact or lesson ID, and the decision
changed or left unchanged with reason. Mark missing fields unavailable.

For pilot attribution require separate installed Pi and Codex observations
of `cg_situation_inspect_v1` before edits, isolated from direct file and
GitHub reads. Require independent comparison with the pinned Git source
after attribution. Reject operator smoke, synthetic resources, foreign
bindings and unrelated worktrees. Record each missing client separately.

| Disposition | Decision |
| --- | --- |
| hit | Check binding, scope, revision, digest and source agreement. Use only a verified applicable fact or approved current lesson. Record whether it helped. |
| no match | Record the empty result and plan from Git unassisted. |
| stale | Reject the old revision or digest and request refreshed evidence from its owner. |
| denied | Preserve the denial. Never bypass it or perform a protected action. |
| unavailable | Record timeout, missing service or missing receipt and continue unassisted within existing authority. |

Keep the reported disposition even for a rejected hit. Record rejection and
reason separately. Reject foreign, revoked and pending lessons regardless of
rank. Missing or rejected advice leaves mandatory checks and holds intact.

### Check the pre-edit boundary (#479)

Run the [ordering probe](../../tests/scripts/probe-edit-ordering.py) from
the repository root with a trusted CLI binary. Use the actual Pi executable
instead of a launcher that starts services. The Codex probe reads model
metadata from `~/.codex/models_cache.json` for freeform patches and unified
exec. It trusts its generated hook for the disposable invocation only.
Both probes use a local scripted provider and temporary workspaces under
the home directory. No CG admission or model credentials are needed.

```powershell
py -3 tests/scripts/probe-edit-ordering.py codex codex
```

```sh
python3 tests/scripts/probe-edit-ordering.py pi /absolute/path/to/node_modules/.bin/pi
```

On 2026-12-26 Windows Codex CLI 0.180.0 (`exec`, patch and shell) and
WSL Pi 1.10.0 (print, edit, write and bash) observed the original text
before each attempted write. Denial preserved it and the allowed retry
changed it. **Every tested tool also wrote with its callback absent.**
The `absent` control reproduces that gap. A passing probe establishes
ordering only for these tools with the callback present.

Keep mandatory integration disabled until the host independently requires
the current turn result. A missing callback cannot count as a receipt.
Before further edits, invalidate prior advice on workspace, branch, revision,
target set, issue requirements or policy changes. A failed refresh leaves
the old receipt superseded. Under [#475](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/475)
only dispatched ADVISORY optional lookup loss permits visible unassisted
continuation. Preserve launcher failure exit 2 and independent authorization.
The probe does not exercise scoped reads, opt-out or refresh.

Use the [isolated consultation checks](../edit-consultation.md) to
exercise the Rust policy, Pi extension and Codex adapter with a private
task snapshot and a loopback provider. Keep the absent-callback control.

## After verification

QA links the pre-edit row to the #480 session record, issue, base SHA,
changed tree, final SHA, PR and independent test, architecture and CI
results. Record the observed outcome of the decision in the completion
matrix. Keep missing linkage marked unavailable and a changed head pending
fresh checks. Never infer success from PR text or reconstruct a receipt.
Assistance grants no permission, acceptance, delivery or learning credit.
#511 needs real pilot evidence and #486 owns two-task learning acceptance.

## Sanitized scenarios

These simulated rows share issue X, workspace W, file F and revision A.
Each row is a separate case. IDs stand for evidence references.

| Criterion | Client and receipt | Observation | Expected work record |
| --- | --- | --- | --- |
| CG16.07-1 | Pi v1, R1 | hit, digest D matches A, approved lesson L | Link R1 and L. Add a timeout test for F because L identifies that risk. Link its actual result separately. |
| CG16.07-1 | Codex v2, R2 | hit, lesson foreign, revoked or pending | Reject each variant, record reason and leave test plan unchanged. |
| CG16.07-2 | Codex v2, unavailable | timeout, older pending lesson P | Record unavailable and unassisted. Ignore P and run only authorized checks. |
| CG16.07-2 | Pi v1, R3 | stale, revision B | Reject R3 for A. Keep verification open until current evidence arrives. |
