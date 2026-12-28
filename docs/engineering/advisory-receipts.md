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
| no match | Require a validated empty result for this scope and revision. Record it and plan from Git. |
| stale | Reject the old revision or digest and request refreshed evidence from its owner. |
| denied | Preserve the denial. Never bypass it or perform a protected action. |
| unavailable | Stop required work. Only a dispatched optional ADVISORY lookup may degrade, with a visible warning and no context. |

Keep the reported disposition even for a rejected hit. Record rejection and
reason separately. Reject foreign, revoked and pending lessons regardless of
rank. Missing or rejected advice leaves mandatory checks and holds intact.

### Consultation policy (#593)

The [application policy](../../crates/gateway-application/src/edit_consultation.rs)
uses the trusted operator's project binding before dispatch. Prompt text,
hook fields and model rewrites cannot select the mode. Explicit inspections
stay at the root hook boundary. Consent, effect and release checks remain
independent. A continuation only concerns starting the solver.

| Observation | CG development (MANDATORY) | Other trusted project (ADVISORY opt-in) |
| --- | --- | --- |
| Disabled by operator | No lookup. Stop with opt-out reason. | No lookup. Keep consultation disabled. |
| Fresh scoped hit | Require delivery in the actual solver request. | Require delivery in the actual solver request. |
| Verified current no-match | Continue with the empty result. | Continue with the empty result. |
| Optional retrieval lost after dispatch | Stop. | Discard context and warn visibly before continuing. Missing warning acknowledgement stops the turn. |
| Unknown identity, malformed profile or reply, stale evidence, denial, missing callback or delivery, failed dispatch or launcher | Stop and report the failure. | Stop and report the failure. |
| Input, context or total deadline exceeded | Stop. | Stop. |

Use the [guarded entry](../edit-consultation.md#guarded-entry-point) for
the single-submission mandatory pilot. Do not infer enforcement from the
presence of a callback. Keep launcher failure exit 2. Require fresh
validation before retry and never carry a late result into another turn.
Count UTF-8 bytes before dispatch (8192 maximum) and after final context
serialization (4096 maximum). Include retries, serialization and delivery
checks in one monotonic 5000 ms budget. Limits are inclusive. An earlier
optional retrieval timeout differs from exhaustion of that total budget.
Do not truncate, fall back to a model rewrite or downgrade required work.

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
| CG16.07-2 | Codex v2, unavailable | dispatched optional ADVISORY timeout, older pending lesson P | Record unavailable and unassisted after a visible warning. Ignore P and run only authorized checks. |
| CG16.07-2 | Pi v1, R3 | stale, revision B | Reject R3 for A. Keep verification open until current evidence arrives. |
