# RCA479 Windows hook deadlines

2026-12-26 · Local fix requested by operator · DEVELOPMENT, FULL_PATH,
freeze off · R1 to R3 · coordinator owns this checkout on
`test/479-edit-ordering` at 49d5e205d8f2a26e6ac1e32963b600483e4b50f7.
[Issue 479](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/479)
provides context. Exclude its existing probe and advisory edits, Pi, policy,
trust decisions, other workspace behavior and publication. Codex 0.180.0
advisory unavailable, Pi absent. Receipt, digest, #480, #484 and #485
unavailable. Continue from Git. No previous repair attempt.

## Evidence and gate 1

E-h-1 Windows Codex logs_2.sqlite, codex_hook_timing IDs 56043310–56045671
for thread suffix 76c451, 17:46:35–17:47:28 UTC. Both prompts failed at
25,000–25,003 ms and six project guards failed at 5,005–5,016 ms.
E-c-1 [.codex/hooks.json](../../.codex/hooks.json) at baseline launches
Bash for both. E-h-3 [setup](../codex-gateway-hook.md) requires WSL Bash.
E-c-2/3 local ~/.codex/hooks.json starts Ubuntu before cg_global.py:6–11
can skip this root. E-s-1 [handler](../../scripts/codex_gateway_hook.py)
at baseline lines 1287–1305 only needs the turn marker for PreToolUse.

Independent countercheck round 2 confirmed H-h-4. Slow WSL can exhaust
both budgets before local decisions, leaving no guard result. Neither
command has a native path. Project prompt also lacks a host-side deadline.
G-v-1 remains open for the original delay. Host owner needs guest entry,
Git, Python and EOF times for E-h-1 to distinguish H-h-1/2/3. Git alone
cannot explain the global failure. No claim about historical guest state.

## Gates 2–5 and work plan

Three independent reviewers approved A after cross-check. Architecture
and implementation proposed Git shell dispatch, QA proposed native
machine registration. Scores in resolution-record criterion order

| Reviewer | A portable native guard | B absolute Windows registration |
|---|---|---|
| Architecture | 5544535 / 92 | 4232345 / 62 |
| Implementation | 5444535 / 88 | 4232344 / 61 |
| Quality and risk | 5444524 / 86 | 4332434 / 66 |

A averages 88.7, B 63. Both remove WSL from local decisions. A preserves
Linux and one shared handler with more launcher testing. B risks drift
and breaks other hosts if committed. Both are reversible by restoring
registrations and scripts together and reviewing trust. C extending
timeouts fails H-h-4. QA challenged portability, implementation challenged
pipe cleanup, architecture required error denial. All retained scores
with R1–R3 below. No remaining design dissent.

Ready for local implementation. First update project registration and
handler, then the local global skip, tests and setup. Two repair retries.
Do not grant trust. Baseline E-h-1 and unconditional dispatch above.

* R1 Run registered commands from nested Windows and Linux paths.
  Windows marker and global project skip must need zero guest launches.
  Same-turn marker denies, fresh turn allows, malformed input denies.
* R2 Simulate stalled guest, missing launcher and partial output. Expect
  exit 2 within 25 s, no partial approval, explicit marker before launch.
  Successful guest output and optional worker fallback must survive.
* R3 Run focused gateway tests, verify local routing, inspect diff and
  documentation. Installed trust and full qualification require separate
  evidence. Recovery owner reviews changed commands in /hooks.

## Execution and completion

2026-12-26 · A implemented locally. Git blobs for project registration,
handler, hook tests and setup respectively are 941916ed, d80e948c,
ac5f2a9f and 8953a94a. Local ~/.codex/cg_global_windows.py and
~/.codex/hooks.json SHA-256 prefixes E298C7873188 and C4F00C177E66.
The existing global guard and Linux guest script are unchanged.
To roll back locally restore the original Ubuntu invocation of cg_global.py
and restore the project files together. Review trust again.

| Check | Evidence | Result |
|---|---|---|
| R1 | Ubuntu WSL python3 -B -m unittest discover -s tests/codex-local -p test_gateway_hook.py | 44 passed |
| R1 | Windows py -3 -B same discovery with -k registered_hooks -k native_guard -k windows_prompt -k inspection_is_scoped | 5 passed including nested command, denial and stat errors |
| R2 | Windows disposable Git root and nested path with spaces. Registered command with guest argv replaced by isolated Python flushing partial stdout then sleeping 60 seconds | Exit 2 after 21.395 s, stdout empty. Same turn denied in 0.367 s, next allowed in 0.354 s. Missing executable failed in 0.365 s and retained denial. |
| R3 | Global command for project and child, mocked subprocess for sibling | Exit 0 in 0.097 and 0.090 s, zero guest calls for project in mock, sibling forwarded original bytes |
| R3 | WSL unittest discovery tests/desktop/test_transport.py and tests/codex-local/test_lifecycle.py, git diff --check | 8 and 4 passed, diff clean |

Verifier plan-file unavailable locally, including from WSL. No previous
verifier result, history hints or post-check receipt available. Native
checks cover [desktop transport](../../tests/desktop/test_transport.py)
and [lifecycle](../../tests/codex-local/test_lifecycle.py). No CI, live
installed inspection qualification or publication. Architecture,
implementation and QA independently accepted the local result after
reviewing the diff and R1–R3 observations. Gates 1–5 passed for H-h-4,
gate 6 passed locally, gate 7 recorded. AWAITING_VERIFICATION for
activation. The operator owns trust review of both project commands and
the user prompt command, then a fresh Codex session and hook timing check.
Other global workspaces still depend on WSL. No change to #479 acceptance.

## 2026-12-26 follow-up · local activation and service recovery

The operator explicitly authorized trust for the three reviewed commands.
After checking the file identities above, the coordinator updated only
their existing trusted hashes. A fresh Codex app-server hooks/list query
reported both events trusted at both project and user level. The user
PreToolUse registration stayed unchanged.

E-h-4 · Direct Windows registration test before recovery returned exit 0
in 0.668 s with service_unavailable. The local ordinary endpoint on port
18093 returned HTTP 503 runtime_quarantined. Docker reported healthy.
The installed ingress counts one remaining job against concurrency one.
The ordinary registry marker dates to 2026-12-25 14:57:36 UTC. Service
logs recorded quarantine at 14:57:49. The dedicated runtime logged a
13.61 s POST ending at 14:57:50. These observations explain persistent
unavailability. They do not identify the original cancellation mechanism
or establish a link to the Windows deadlines in E-h-1.

E-h-5 · Following the [recovery procedure](../local-model-runtime.md),
checked exclusive registry use and the dedicated backend network. Stopped
the cg-codex-ordinary service and runtime, verified both had exited and
their PIDs were gone. Archived the single reconciled marker under
ordinary/state/reconciled-20261226-rca479. Started and warmed the pinned
runtime model, then started the service. No changes to registry, model
qualification or quarantine policy. The installed image lacks the
[RCA565](RCA565.md) preload path. Cold dispatch remains a recurrence risk.

E-h-6 · Both containers healthy, /ready HTTP 200, no inflight jobs.
The README control now returned unsupported_intent. The English rules
fixture from [ordinary input qualification](../../tests/scripts/qualify-ordinary-input.py)
returned validated in 1.420 s and PreToolUse completed in 0.347 s.
Both returned exit 0. Local recovery verified through registered commands.
Full interactive session timing and CI remain unverified. Verifier planning
was unavailable for this documentation update.
