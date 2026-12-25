# EPIC-16 adoption audit

[Parent #501](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/501)
closed after [PR #562](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/562).
The [live follow-up](#live-follow-up) records the later #511 pilot separately.
The [policy](project-lifecycle.md) governs ordinary work. No product catalog,
process v1, host permission, database or client implementation changed.

## Real baseline

[Issue #544](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/544)
scoped a customer-search modification under TST-01 through TST-03.
[PR #547](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/547)
targeted main at `d072e49db858779cfaf56842a12a633a1ff77876` with head
`d5c976f6dc5810b66001e38e14ed738bec9dc249`. GitHub recorded merge
`e5a4c39f34e0d14a2813eb8c47ffd85e4d8732ce`.
Review [format](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496369),
[Rust and quality](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496488)
and [closure](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51579496331)
against that head only. The [receiver report](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/d5c976f6dc5810b66001e38e14ed738bec9dc249/docs/ordinary-input-qualification.md#customer-search-modification)
reports 16 installed cases and nine synthetic tests. It stops before completion.
No submitted PR review or attributable pair of pre-edit reads was identified.
The merge shows a delivery effect. Authority, mode selection, independent
review and use of this later policy cannot be reconstructed from that effect.

## Candidate walkthrough

The coordinator bound ordinary implementation authority to a local task
branch from the merge above, DEVELOPMENT, FULL_PATH, freeze off. Parallel
owners handled #505, #507 and #508 in isolated checkouts. The coordinator
integrated the shared policy. No publication, closure or cleanup decision
is implied. Verifier planning was unavailable. No historical results or
review suggestions were returned. Work continued unassisted using Git.

The following manual contract observations at `361d0ef` group the scenarios
by relevant EARS suffix. The #511 row adds the subsequent baseline review. Each row is PARTIAL pending
candidate review and applicable checks, except the blocked live gate.
Repeat against the proposed head and record actual results externally.

| Child and ID prefix | -1 procedure and observation | -2 countercheck and observation | Owner and source |
| --- | --- | --- | --- |
| #502 CG16.01 | Compare policy and lock, identical SHA independent of branch | Substitute a different pin on paper, dependent decision held for restoration | Maintainer, [profile](project-lifecycle.md) |
| #503 CG16.02 | Read effective settings, ordinary planning allowed, unadmitted hardening held | Walk current approval versus missing, denied, unsupported and old context, only current bounded answer allowed | Hook owner, [root](../../AGENTS.md) |
| #504 CG16.03 | Trace #479 through R4 and R6, return to owner, equivalent bounded R5 evidence reusable | Simulated key user leaves acceptance open | Requirements, [selection](../../.agents/skills/three-amigos-requirement-gatekeeper/SKILL.md) |
| #505 CG16.04 | Trace confirmed cause and risks once into independent Gate 2 | Invalidate cause or remove contributor, no repair approval | Incident lead, [resolution](../../.agents/skills/rca-three-amigos-resolution/SKILL.md) |
| #506 CG16.05 | Compare the two distinct procedures and owners | Replace A with B, old report cannot verify CG16.02-2 | QA, [matrix](project-lifecycle.md#completion-matrix) |
| #507 CG16.06 | Inspect run-file guard, declared association needs explicit selection | Remove database or shard on paper, narrower results survive, full gate held | QA, [checks](../declarative-quality-gates.md) |
| #508 CG16.07 | Apply simulated R1, timeout test added | Simulate timeout and pending P, no use or new rights | Developer, [examples](advisory-receipts.md) |
| #509 CG16.08 | In temporary Git, fast-forward B and model closed issue, skip closure, untracked file blocks cleanup | Before merge A absent from main, queued state retained, A evidence stale after B | Delivery owner, [exercise](project-lifecycle.md#disposable-recovery-exercise) |
| #510 CG16.09 | Follow profile links to five owners | Inject edit request and invented route, both reported with file and line | Maintainer, [audit](../../tests/codex-local/test_lifecycle.py) |
| #511 CG16.10 | BLOCKED, baseline lacks attributable pilot and adopted review | Old CI plus fixtures leave live acceptance open | Pilot owner, [handoff](advisory-receipts.md) |

## Review of the integrated candidate

At `04eb7ff` a clean Linux clone ran 41 Gateway hook tests, four lifecycle
tests, six resolver tests and four shard fixture tests successfully. The
first WSL run in a Windows-linked worktree could not resolve its Git path.
The native clone restored that prerequisite. These are focused contract
checks. Shard fixtures do not execute the full gate.

Separate analyst, architecture and QA reviews identified a stale README
CI description, ambiguous learning ownership and two missing negative
examples. Compare the corrected README with the [workflow](../../.github/workflows/rust.yml).
The audit now flags an inline inspection used to justify an edit and an
invented flag on a valid route. Review surrounding prose manually as well.
Repeat the focused checks after these corrections before using the results.

## Original delivery decision

For CG16-E1 through E4, the reviewer must trace a real adopted issue and PR
from request authority, mode and review findings to applicable CI, head and
base, delivery decision and [client references](advisory-receipts.md).
Compare the separate Pi and Codex calls with Git and record their influence.
Reuse [#477](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477)
or equivalent accepted [#486](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/486)
evidence once. Both client records were missing for #562. #479 pre-edit,
#480 linkage, #481 capture, #482 curation, #483 reuse, #484 refresh and
#485 recovery remain unverified for this task. Only #486 under #475 owns
two-task learning acceptance. The owner closed the parent separately and
kept #511 open for a new pre-edit observation.

## Live follow-up

[Issue #511](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/511)
used the [#477 pilot contract](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477)
on 2026-12-24. The owner requested live qualification and authorized a
documentation PR, merge after successful checks and task cleanup. The
coordinator selected DEVELOPMENT, FULL_PATH, freeze off and R5 review
for this file only. The analyst checked developer value, the architect
checked the installed boundary and QA independently compared the evidence.
These were separate agent reviews. No human acceptance is inferred.

### Installed client observations

Before editing the clean checkout at
[`551b802f9d6210011bad9d81a4e2a7a997fc598b`](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/551b802f9d6210011bad9d81a4e2a7a997fc598b),
the operator prepared private copies of both scoped admissions using the
[Git publisher](../../scripts/publish-local-project-facts.py). Each mapping
matched the checkout, its own launcher session and the installed scope
`workspace-example / project-example / binding-example`. These default
identifiers also occur in fixtures. Only the two refreshed Git resources
below qualified. The active profiles were unchanged.

| Client and initialize identity | Staged mapping revision | Request prefix | Workspace / edge |
| --- | --- | --- | --- |
| WSL Pi 1.10.0, `pi` | `project-facts-73c428c957fc0cf1c6f8c75d0f483e2c` | `pi-511-` | ok 9 / ok true |
| Windows Codex CLI 0.180.0, `codex-mcp-client` | `project-facts-793051a0f1e384eacb75f4e1cb707006` | `codex-511-` | ok 9 / ok true |

Append each resource ID to the prefix for the four correlation IDs.
Each client discovered `cg_situation_inspect_v1` through `tools/list`
and called it twice against its installed WSL Gateway. A local stdio
relay recorded initialize identity, discovery, requested operation,
correlation and returned status. The requests contained references only.
No project files or GitHub tools supplied answers during attribution.

- Use the [Pi scoped read](../pi-local-setup.md#reproduce-a-scoped-read)
  with context files, skills and built-in tools disabled. The two nested
  codemode calls `call_vz4h36qg/1` and `call_vz4h36qg/2` each had matching
  start and end events with `isError=false`. The process ended before final
  model prose. Only the completed MCP results count. The earlier Node
  transport probe is excluded.
- Start the installed Codex app-server with an isolated home, plugins
  disabled and only the staged Gateway. Start a read-only ephemeral thread
  and invoke `mcpServer/tool/call` for the two references. Both replies had
  `isError=false`. This measures direct client invocation, not autonomous
  model selection or persistent learning.

| Resource ID | SHA-256 of compact sorted UTF-8 document | Independent Git check |
| --- | --- | --- |
| `cg-project-cargo-workspace` | `055df9ca2de34657674fa46ddfc45342e1ef0f0f0a38e8a05120cf90807a7d49` | Nine unique members in [Cargo.toml](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/551b802f9d6210011bad9d81a4e2a7a997fc598b/Cargo.toml#L3-L13) |
| `cg-project-cgsl-dev-edge` | `2a8a91890cb94106324a5be30d8f873d6a7ade23d4a7d7436b57a272695f8ba1` | Only a development edge in the [application manifest](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/551b802f9d6210011bad9d81a4e2a7a997fc598b/crates/gateway-application/Cargo.toml#L19-L21) |

After both reads, compare each scope, explainability session and revision
against its mapping, recompute both document hashes and compare the
provenance revision and values against Git. All four matched. Both clients
were hits. The member count confirmed scope. The dev-only edge added a
dependency guard check to this documentation task. On the pinned source,
`bash tests/scripts/check-architecture.sh` passed and
`python3 -B -m unittest discover -s tests/architecture -p test_dependencies.py`
passed all 11 tests including `test_cgsl_application_edge_is_dev_only`.

### Acceptance and recovery

For CG16.10-1 use the PR linked to #511 for the documentation head, review,
checks and actual merge decision. Retain the source SHA above for the
pre-edit observations. Require current applicable checks and unresolved
objections cleared before delivery. A docs-only workflow filter supplies
no new full Rust qualification. Unlike #547 and #562, this change has
separate attributable pre-edit results for both clients.

For CG16.10-2 the original missing pair held live acceptance. Repeat the
following negative checks without mutating production.

| Controlled case | Procedure and disposition |
| --- | --- |
| Stale or foreign evidence | In-memory QA comparison rejected substitutions of scope, smoke ID, old revision, digest or document for each of four responses. These are comparator checks, not server denials. |
| Hook denial | In [hook tests](../../tests/codex-local/test_gateway_hook.py) exercise mixed requests and turn-scoped admission. Stop before planning or reuse. |
| Missing independence | In the manual R6 walkthrough remove QA and substitute a role pass. Keep the decision open until independent review returns. |
| Advisory outage | Verifier planning was unavailable. Record the gap and use native checks. A simulated timeout with a pending lesson stays unassisted as in the [receipt examples](advisory-receipts.md). |

This pilot observes the manual pre-edit use case only. Default #479
automation, #480 linkage, #481 capture, #482 curation, #483 reuse, #484
refresh and #485 recovery remain unverified here. Reuse these observations
once under #477. Only #486 can accept the two-task learning outcome.

## Codex pilot on the snapshot task

On 2026-12-25 the [#477 pilot](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/477)
used [#478](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/478)
as the next task. Both Codex reads preceded edits on clean main at
[c88ce06](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/c88ce06aee42be8a51b845ced4b35a7309da0108).
The test change uses a separate worktree based on that commit. The receipts
apply only to the original checkout and revision.

Windows Codex CLI 0.180.0 used an ephemeral read-only app-server thread,
an isolated home and the staged Gateway as its only MCP server. The client
called `cg_situation_inspect_v1` directly with references only. No file
or GitHub tools supplied answers. The staged mapping
`project-facts-e754fa5857f653b9f1dffe08c52bd2aa` matched the launcher session
and scope `workspace-example / project-example / binding-example`.
Remove the prefix `codex-477-478-` from each correlation ID to get the resource ID.

| RPC | Correlation ID | Result | SHA-256 of the canonical document |
| --- | --- | --- | --- |
| 3 | `codex-477-478-cg-project-cargo-workspace` | ok, 9 | `89714e0be385222c03151834c765cb1c0484e5e579cf7d0773d91c9174ec2cf1` |
| 4 | `codex-477-478-cg-project-cgsl-dev-edge` | ok, true | `c0d5a2ea15643a45acc1decac4fd87ae02e478eaae49913cc51f821acef46de6` |

After retrieval, QA independently checked the Git manifests, source revisions,
scope, session, mapping and recomputed digests. Substituting a digest, revision,
smoke ID or foreign binding in each reply failed all eight comparisons.
These checks exercised the comparator. The architecture guard and all 11
dependency tests passed on the source revision.

The count confirmed inventory size. RPC 4 changed the test plan for #478.
A refresh must detect a change of dependency kind even when the crate names
stay the same. The [publisher regression](../../tests/architecture/test_project_facts.py)
moves `gateway-cgsl` from development to normal in a temporary Git repository.
The publisher must reject the new claim, leave no candidate and preserve the
previous file. This exercises the existing publisher only. Snapshot freshness
and atomic publication remain with #478.

The regression passed locally on Linux. To reproduce it, use Python 3.11
or later and native temporary storage.

```sh
python3 -B -m unittest discover -s tests/architecture -p test_project_facts.py
```

Pi 1.10.0 returned no completed CLI calls. The owner deferred Pi to a separate
plugin effort. The two-client criteria remain open. AC3 still requires the
actual #478 PR and its checks. No automated learning was observed.
