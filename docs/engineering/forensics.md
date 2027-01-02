# Investigate a development MCP failure

[EPIC-17 #522](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/522)
uses a single bounded diagnostic writer and the existing EPIC-15 journal.
This procedure is for an authorized operator on a trusted Linux filesystem.
Treat an exported case as restricted evidence. Keep it outside client access.
The ordinary advisory pilot can continue if diagnostics or memory are unavailable.

## Installed MCP boundaries

The trusted launcher can add `--diagnostic-format json-v1` for structured
stderr or `--diagnostic-format console-v1` for local reading. Omitting the
option keeps legacy diagnostics. Stdout remains reserved for MCP. Filter
diagnostic records by schema version, severity and diagnostic code. Keep
method spans separate. Identify a span by instance, request and span number
inside its authorized scope. Do not equate transport IDs with task IDs.

For a low-volume sample, use `--method-log stderr --method-sample-every 4`.
Only eligible requests with a host sequence divisible by four contribute
method events. Do not use this sample for completeness or assignment
reconstruction. Remove the sampling option before selecting a mirror or
an assignment. See [native checks and release gaps](observability-qualification.md).

With method logging enabled, a scoped v1 tool call can produce two
additional child spans under `tool` ([#391](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/391)).
Use a forensic reader built with these operation names before capturing
new segments. Earlier strict readers may reject them. Existing segments
and MCP protocol replies keep their original format.

| Span | What it establishes |
|---|---|
| `facade` | The daemon actually called the application. Classification uses the existing structured diagnostic classes. An unknown envelope without a diagnostic or an explicit ok status remains unknown. A version rejection before the call emits no facade span. |
| `output_check` | The daemon checked the envelope against size and disclosure constraints. An oversized envelope yields validation and a disclosure refusal yields denied. A returned check can still carry an application error. |

Neither span proves transport delivery, consent or successful execution.
Free text, session v2, private reads and credential-bearing requests keep
their exclusions. No new instrumentation is claimed inside semantic
compilation, planning, policy, consent, session execution, model calls,
connectors, durable storage or independent verification. Those integrations
and graceful shutdown coverage remain blocked pending their owner tests.

The [stdio test](../../crates/gateway-daemon/tests/codex_isolation.rs)
uses the built `cg-mcp` executable, a synthetic admitted workspace and a
local situation lookup. It checks correlation, parentage, timing and
outcomes alongside pre-dispatch rejection and private read exclusion.
Run `cargo test --offline -p gateway-daemon --test codex_isolation --test local_mcp`
and `cargo test --offline -p gateway-daemon --lib local_mcp::`.

## Capture and lookup

1. Build with `cargo build --locked -p gateway-daemon --bin cg-mcp --bin cg-forensic`.
   Use the existing trusted launcher and workspace admission. Keep method
   logging off by omitting both optional flags. For diagnostics alone add
   `--method-log stderr`. For an incident add
   `--method-log ABSOLUTE_NEW_FILE --method-assignment ABSOLUTE_PRIVATE_ASSIGNMENT_JSON`.
   Supply the operator's [Assignment](development-verification.md) object alone.
   Configure the trusted launcher with the exact installed name and version.
   For [Codex CLI 0.180.0](qualification.md) use `--client-name codex-mcp-client`
   and `--client-version 0.180.0`. Use `codex` only for clients that initialize
   as `codex`. Both names use `codex` in the forensic profile. Pi uses `pi`
   in both places. Never derive the assignment from
   wire IDs, clientInfo, prompt text or environment secrets.
2. Start a fresh process for each admitted assignment and attempt. The
   binding digest covers the version, client and entire assignment including
   owner, scope, session, run, task revision, issue, head and CI attempt.
   When these are unavailable the operator can still diagnose locally.
   An absent or mismatched assignment yields a null binding and cannot
   support a case. Never backfill IDs or attach an earlier failure to a later run.
3. Match the last numeric part of the server correlation within the process
   to `context.request`. The process nonce separates restarts. Inspect
   `local_call_finished` on stderr for transport acceptance. A span return
   alone cannot prove delivery. The private JSONL segment contains only
   [typed events](../../crates/gateway-application/src/observation.rs).
   Free text, session v2, private resource reads and credential-bearing
   frames are excluded from method tracing. Never ingest raw stderr.
4. Stop the producer. Pin the closed segment independently with
   `sha256sum "$TRACE"`. Create an owner-only private JSON profile with
   `version` 1, the original `assignment` object, `client`, absolute
   `admission`, `workspace` and `trace` paths, lowercase `trace_sha256`,
   `expires_at` in Unix seconds and `revoked` false. The admission must still
   map the workspace to the exact owner and scope with sessions enabled and
   the principal listed as issuer. No client may control these files.
5. Run `cg-forensic "$PROFILE"`. Each lookup rechecks permissions, current
   mapping, expiry, digest and scope. Exit 2 with no case means a gap.
   On success inspect each request's ordered events, parent spans, elapsed
   microseconds and `first_failure` sequence. A null first failure means no
   failure observed. Investigate incomplete, conflicting or duplicate
   observations. There is no global ordering across requests. Whole
   requests lost during saturation may leave no events. Compare with
   independent client receipts before drawing conclusions. A hook failure
   before dispatch has only the [bootstrap signal](../codex-gateway-hook.md)
   or an explicit missing observation.

## Independent review and learning

Keep the case reference and version with the scoped work record (#508).
Record product impact, engineering diagnosis, QA reproduction, two competing
hypotheses and counterevidence separately. Pin evidence with distinct SHA-256
references in the [private decision](../../crates/gateway-application/src/forensics.rs).
Use distinct nonzero numeric reviewer identities from the admission owner.
Only the operator can attest their independence. No free text enters telemetry.

For example, a lost reply could indicate a slow worker or blocked diagnostic
output. Reproduce with identical inputs and a draining reader as control.
Record whether responses resume when the reader drains. A single timeout
without reproduction stays unresolved. Leave `confirmed` and `approved`
false. Keep the RCA decision separate from the repair proposal (#456).
Use the independently reviewed regression and repair evidence in the
[existing verification path](development-verification.md). A qualifying
failure needs a complete request. Capture still needs current authorization,
a failed journal receipt and a verified fix. Neither a case nor a pending
lesson permits an edit, publication, merge or access change.

## Loss, retention and rollback

The adapter queues 512 records, drops on saturation, and waits up to 50 ms
for drain. The embedding host can inspect `Server::dropped_observations`.
A blocked writer may lose diagnostics at exit. Each private segment is
create-only, mode 0600, at most 1 MiB and 4096 records. Path, permissions,
link count, identity and size are rechecked before append. Rotate by
restarting with a new path. Never append to the previous file. A torn
line invalidates the snapshot. Retain the original for authorized review.

On revocation stop tracing, revoke the profile and grant, review retained
copies under the workspace retention policy and use existing erasure controls.
Expiry denies access through the projection. It does not erase filesystem
copies. Remove method sampling, assignment and logging flags together to
roll back method logging. Omit the format option for legacy readers. Remove repair
admission to stop reuse. Preserve original journals and unresolved decisions.
Roll back the hook configuration and both supervisors together.

## Qualification record

Base [ebb81bf](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/ebb81bfcf88bf03e4f7d9c1f4a0bab8847cb52a0).
[PR #521](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/521)
at [2a84f4e](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/2a84f4e34729b1681e10c3ead2f7330c6734e657)
remained open. Retain opt-in flags, host correlation and create-only mirror.
Supersede synchronous writes with the bounded adapter. The original
[CI run](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/51142707368)
failed Rust, RC1 and quality checks. SonarCloud, format and closure passed.
These results do not qualify the replacement.

Under WSL Ubuntu the PR's `cargo test --locked -p gateway-daemon --lib local_mcp::`
passed 25 of 27 tests with default temporary storage. Both mirror fixtures
failed to find files. With TMPDIR in a private 0700 directory all 27 passed.
`cargo check --locked --workspace` passed. With the original debug binary
the blocked 4096-byte stderr pipe stalled after 5 of 103 replies. The
two-second observer terminated it. No client payload was recovered from
the available logs.

Run these checks from the repository root with a private native Linux home.
Pass the actual build directory when using a nondefault Cargo target.

```sh
cargo test --locked -p gateway-daemon --lib -- local_mcp:: forensic development:: trusted_file::
python3 tests/scripts/qualify_mcp_trace.py target/debug/cg-mcp
python3 tests/scripts/qualify_forensic.py target/debug
python3 -B -m unittest discover -s tests/codex-local -p 'test_*hook*.py'
```

The local replacement at `699d706` used the same Linux harness. Each row
measures 100 pings in an unoptimized build on a shared WSL host. These
are observations, not a latency budget or a production speedup claim.
[#393](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/393)
has no ratified numerical threshold in its issue description.

| Revision | Mode | Median µs | p95 µs | Pings/s |
| --- | --- | ---: | ---: | ---: |
| 2a84f4e | Disabled | 396.1 | 562.5 | 2381 |
| 2a84f4e | stderr | 550.8 | 867.2 | 1683 |
| 2a84f4e | Mirror | 554.2 | 843.2 | 1703 |
| 699d706 | Disabled | 292.5 | 358.1 | 3392 |
| 699d706 | stderr | 282.4 | 338.7 | 3469 |
| 699d706 | Mirror | 275.6 | 343.5 | 3561 |

All nine replacement scenarios met their oracles. With stderr blocked
all 103 replies matched after normalizing server correlation. Ten starts
and nine terminals were visible, so diagnostic completeness was lost.
The normal mirror run produced 207 starts and 207 terminals. Existing
and invalid targets, a zero file-size limit and /dev/full preserved
responses. Relative targets were rejected. No seeded canary appeared
in the checked outputs. With a paused receiver, the Rust saturation test
observed 256 drops in 512 submissions. No real disk was filled.

| Synthetic launcher | Assignment attempt | MCP events | First observed failure | Unavailable |
| --- | ---: | ---: | ---: | --- |
| pi | 2 | 6 | sequence 4 | installed client, independent review |
| codex | 2 | 6 | sequence 4 | installed client, independent review |

Both CLI fixtures reprojected identical cases. Foreign scope, wrong client,
expiry, revocation and missing trace yielded no export. Hook checks passed
under Ubuntu (50 tests). On Windows five new supervisor checks passed and
the POSIX observer was skipped. The existing native hook suite reported
19 errors and one failure involving POSIX APIs and permissions. Installed
host behavior and protected external effects remain unqualified.

## Hosted qualification of the replacement

The [first coverage run after formatting](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/52352357920)
for [PR #648](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/648)
at `bd598665e91f723c6b02643720691559209bd9e9` failed two gates.
The [subprocess tests](../../crates/gateway-daemon/tests/local_mcp.rs)
now check invalid launcher combinations and distinguish matching,
foreign, malformed and absent assignments. A rejected assignment must
leave the trace unbound. The test checks that the request canary stays
out of the private mirror.

The [replacement run](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/actions/runs/52361858594)
at `e5a21549bc3041f9806efa82fa97a41fd513d28d` passed Rust stable,
all four quality shards, the aggregate and RC1. The foundation and
application artifacts report the following covered lines.

| Report and file | Before | After |
|---|---:|---:|
| local-mcp-coverage.json, bin/cg-mcp.rs | 115/142 | 139/142 |
| local-mcp-coverage.json, local_mcp/mod.rs | 422/477 | 457/477 |
| cg11-coverage.json, gateway-daemon | 26097/27483 | 26159/27483 |

The WSL coverage reproduction yielded different line totals and failed
the local threshold. The table uses hosted results only. The last
confirmed Sonar result at the time of this comparison covered `bd59866`.
Check the current PR head separately before delivery.

## Remaining pilot evidence

[#530](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/530)
remains open. For [#486](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/486)
record the eligible pair before observation, including separate issue and PR
links, immutable revisions and a clean control. Task A needs an installed
client failure, scoped trace, independent RCA, reviewed fix, failed and
successful regression evidence, receipt and curated lesson. After restart,
task B needs the other installed client and a recorded decision before and
after retrieval. Repeat the fixed input without retrieval and with missing
telemetry. Report adverse results, latency and effort. Prior pilot reads,
synthetic assignments, simulated GitHub responses and database counts
cannot qualify this pair. Require current CI, Sonar and owner review before merge.
