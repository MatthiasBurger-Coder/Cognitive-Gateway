# Durable session recovery (#276)

The review used requirement, architecture, automation and test role passes on
`620baa2`. #272 supplies the scoped contracts and journal port. #273 owns the
shared coordinator and PostgreSQL host. #274 supplies the native mutation and
independent After path. #275 supplies revision-bound consent and live
withdrawal. These dependencies support the native structured connector slice.

The two local entrypoints share the same journal. `cg-mcp` runs normal session
commands and `cg-local` exposes the explicit trusted `session.authority`
recovery operation. The PostgreSQL adapter conditionally commits under a
scope-row lock. It commits the owner command outcome, checkpoint, revision,
fence, reservations and records in one transaction. Committed commands are
retained for owner-scoped lookup. The mutation's dispatch identity and ordered
request digests bind the exact inventory and typed arguments, including any
configured provider key. The connector checks provider-key shape against its
discovered inventory before release.

| ID | Requirement | Production path and automated evidence |
| --- | --- | --- |
| 276-01 | Interruptions before send, after send and before result commit | The installed recovery suite kills the MCP process at provider barriers and while PostgreSQL is processing the result transaction. It checks the external mutation count, preserved dispatch, budget and command outcome. |
| 276-02 | Competing coordinators | The installed recovery suite sends a second Continue from a separate MCP process while the first process owns the send fence. The PostgreSQL adapter compares revision and fence under lock. Acknowledgement and readback each advance the fence. |
| 276-03 | Uncertain effects block | An intent without a committed acknowledgement cannot reach the read path. A committed readback claim can spend its reserved slice once. Lost responses, partial batches, and mismatched change IDs remain inspectable as `outcome_unknown`. |
| 276-04 | Recovery revalidates authority and scope | The installed recovery suite restarts from a committed acknowledgement, uses the provider change ID to correlate independent After, and exercises authority drift. Recovery rebuilds the exact admitted proposal, checks live consent and invokes the current scoped read policy. |
| 276-05 | Corrupt or incompatible checkpoints fail closed | The installed recovery suite replaces the outer journal version and corrupts the acknowledged report in disposable PostgreSQL. The stored document, referenced records and acknowledgement bindings are validated before recovery. |
| 276-06 | External delivery semantics | PostgreSQL makes the local transactions atomic. An external provider may commit before Gateway learns or records the outcome. The Gateway never retries an uncertain mutation and provides no external exactly-once guarantee. |

The first five criteria run through
`installed_effect_recovery_fences_crashes_and_reconciles_only_a_durable_acknowledgement`
in `crates/gateway-daemon/tests/complete_before_sessions.rs`. The fixture starts
the shipped CLI and MCP binaries against disposable PostgreSQL and a controlled
MCP provider. The fixture injects faults at the provider and database boundaries.
It checks the command outcome written with the dispatch reservation and the
absence of a second write after recovery. Criterion 276-06 also uses the
operator and runtime contracts below.

## Storage and restart behavior

The journal retains format v2. The optional readback fields are validated
along with the dispatch revision, provider receipt, lease and reserved
resources. Upgrade all readers and writers of a journal together.
Older completed checkpoints remain inspectable. A pending effect prepared by
a previous binary with an After profile must pass the new exact preparation
comparison before that grant can release an effect. Old in-flight effects
without a committed readback receipt settle as unknown after fencing.
Keep PostgreSQL WAL durability enabled. Journal writes explicitly request
synchronous commit.

The PostgreSQL reference keeps up to 64 sessions and 4,096 command outcomes per
scope. At the retention limit it rejects new entries with `CG_LIMIT_EXCEEDED`.
Recovery keeps the committed command ID, budget and dispatch identity. An
incompatible outer version returns `CG_STORAGE_UNAVAILABLE`. An invalid typed
checkpoint can return `CG_INVALID_SESSION_STATE`. For either diagnostic,
preserve the journal and correlate the original scope and dispatch with provider
records before starting further work on that effect.

The native reference implements correlation through the registered atomic
After export and the authenticated provider change ID. A provider key stays
bound to the original request when the mapping supplies one. A key alone
provides no observed outcome. Recovery does not issue the write again or
perform an unregistered provider lookup. Production provider qualification
and full-session system acceptance remain tracked by #279.

## Reproduce

```bash
RUSTUP_TOOLCHAIN=1.99.1 python3 tests/scripts/cognitive-test-host.py \
  bash tests/scripts/qualify-shared-sessions.sh target/issue-276/shared
bash tests/scripts/check-architecture.sh
python3 -m unittest discover -s tests/architecture -p 'test_*.py'
python3 -m unittest discover -s tests/contracts -p 'test_*.py'
```

The shared runner writes `effect-recovery.jsonl` with the mutation and readback
counts, committed revisions, retained budget and recovered state for each
fault scenario. It also retains the shared runtime coverage report and
transition transcript.

## Local PostgreSQL evidence

The installed recovery scenarios passed on Rust 1.99.1 from the workspace
based on `620baa2`. Each scenario retained the original dispatch and the three
spent action-budget units. The controlled provider recorded these calls.

| Fault | Mutation calls | Readback calls | Recovered state |
| --- | ---: | ---: | --- |
| Process killed before send | 0 | 0 | `outcome_unknown` |
| Process killed after the provider applied the mutation | 1 | 0 | `outcome_unknown` |
| Process restarted with a committed acknowledgement | 1 | 1 | `completed` with verified evidence |
| Current admission changed after acknowledgement | 1 | 0 | `outcome_unknown` |
| Process killed during the result transaction | 1 | 1 | `outcome_unknown` |

The clean 2026-12-02 qualification passed 482 Rust tests and nine direct
CLI/MCP scenarios against disposable PostgreSQL 16. The expanded coverage
gate passed all 24 production files, with a minimum of 95.09% (930/978 lines
in `coordinator.rs`). The [qualification manifest](issue-276-qualification.json)
records the source and executable digests, measured coverage and the five
recovery outcomes. Its raw reports are retained locally under
`target/issue-276/fresh`.

The 2026-12-03 recheck ran the five recovery cases and nine direct CLI/MCP
scenarios with the recorded binaries and a new PostgreSQL instance. The five
recovery records exactly match the retained qualification. The architecture
guard passed, with 117 regression tests passed and one platform skip. All 28
contract tests passed. Formatting and Clippy passed.
