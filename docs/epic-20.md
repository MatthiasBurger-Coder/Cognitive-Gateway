# Developer observability · #626

## Refinement and delivery order

The developer asks which turn CG saw, what was offered, what changed and
how much evidence exists. Use one read-only local web application for the
five views and retain the independent Codex notice. Keep the existing
[decision](decision-evidence.md) and [learning](learning-report.md) owners.
CLI-only inspection lacks a live timeline. A second learning store would
make revocation and attribution harder to reconcile.

| Order | Acceptance example | Counterexample and evidence |
| --- | --- | --- |
| #372, #373, #374, #378 subset | Operator opens an authenticated, scoped read. A keyboard user can change tasks and navigate at 360 px. | Deny a foreign origin, revoked grant or write. Check HTTP and a real browser. |
| #628 | A first submission appears once. Late stages are ordered by observation time. Show source, last refresh and age. | Replay, interruption, timeout, denial and confirmed empty lookup are distinct. Compare installed events to the source. |
| #629 | Match the turn reference in the Codex notice and monitor. Include verification hints only when delivered. | Retry, disabled display, restricted input or tool continuation must not invent evidence or invoke another solver. |
| #630 | Filter permitted project facts by source and revision. Show provenance and retrieval reason. | Revoke access or switch projects with the same filename. Clear details and counts. Check two scopes and pagination. |
| #631 | Follow a reviewed outcome in A through recall in B. Retain dates, constraints and review state. | Replayed capture counts once. Revocation clears dependent advice. Compare interrupted capture with operator status. |
| #632 | Read the selected decision with the existing display grants. Count a recommendation once. | Missing receipt means unavailable. Missing independent change evidence means unknown. Compare with --explain. |
| #633 | Read the frozen cohort and paired observations with denominators and missing values. | Preserve zero, negative and unfavorable deltas. Exclude incomplete pairs. Compare with learning_report.py. |
| #634 | QA observes two real tasks across restart and reconciles both surfaces against independent records. | Exercise outage, recovery, denial, project switch and withdrawal. Synthetic records cannot qualify this gate. |

## Local architecture decision

This decision covers the read-only slice of EPIC-11. It leaves administrative
workflows, release trust and cross-client contracts with their owners.

    Codex -> bounded local event references
    Operator -> private scope and current grants
    Browser -> loopback HTTP -> versioned read projection
                              -> authorized event and fact references
                              -> cg-verify-development --explain
                              -> learning_report.report

A single operator controls the host account and supplies current grants
and authorized evidence. A caller cannot select filesystem paths or a
different executable over HTTP. Revalidate on every read. Keep bearer
credentials in browser memory, never in URLs. Prevent cross-origin reads,
framing, cached results and arbitrary HTML. Never show prompts, excerpts,
filenames, credentials or command output. An opaque reference is still
protected. Avoid logging request bodies, tokens and query strings.
The browser has no write, review, export, enrollment or tool endpoints.
An unavailable owner leaves a gap. Never interpret silence as a no-match.

## Run on native Linux

Use the reviewed checkout with its [Codex hook](codex-gateway-hook.md)
and current ordinary admission. Python 3.11+ serves the entire application.
No browser build, hosted service or external assets are needed.

```sh
export CG_DASHBOARD_DIR="$HOME/.config/cognitive-gateway/monitor"
mkdir -p "$HOME/.config/cognitive-gateway"
python3 -IB scripts/dashboard.py --init-live "$PWD" "$CG_DASHBOARD_DIR"
python3 -IB scripts/dashboard.py "$CG_DASHBOARD_DIR"
```

Initialize once with a new directory outside the checkout. The live-only
opt-in lasts eight hours. Start Codex with the same exported directory in
another terminal. Open the printed loopback address in a private browser
on the host and enter the session key from the terminal. Do not pipe
terminal output into logs. Restart the server to rotate the key. A second
directory argument enables switching between explicitly shared projects
for this same operator. Never share a server across principals.

In the monitor, select the 12-character turn prefix shown by Codex.
Expand a reference for its full ID. The prefix is a display hint only.
The [question pilot](turn-consultation.md) reports lookup outcomes.
The ordinary hook reports analysis status and included verification hints.
Neither establishes a user decision. A timeout, an unavailable service
and a validated empty lookup have separate labels. The last 512 events
are kept in a private journal. Collection is best effort. A busy writer
or unavailable private directory can leave a gap. No prompt is saved.
Updates are polled every five seconds. An observation older than 30
seconds is marked stale. On disconnect the browser removes the current
data and retries. The last successful refresh time remains visible until
the grant expires or the project changes. A timeout and a lost connection
have separate messages. Recovery appears on the first successful refresh.
A denied grant requires a new sign-in.

If no event arrives, compare the checkout root and the registered
launcher, confirm the all-ordinary marker and the process environment,
and check grant expiry and permissions. An unconfigured hook can return
no status. Hiding the summary does not disable explicit event collection.
Unset `CG_DASHBOARD_DIR` in clients and stop the process to roll back.
Retire private files under the operator's retention policy.

## Installed summary check · #629

Start the trusted interactive Codex 0.180.0 terminal with
`codex --no-daemon --no-alt-screen` and the existing all-ordinary enrollment.
The hook supplies its visible status through `systemMessage`. Leave
`CG_CODEX_SUMMARY` unset to show it or set it to `0` before launching
to hide the participation summary. The noninteractive `codex exec`
and `exec --json` probes did not display this message. Model context alone
cannot establish visibility.

The ordinary hook reports `Fact lookup unknown.` alongside task analysis.
Its worker supplies no bound fact lookup receipt. A validated task, empty
verification history or a worker outage cannot confirm an empty search.
The monitor therefore keeps the hook's task stage. Only a separate pilot
or receipt source can record a hit or confirmed no-match. The
[managed Codex pilot](turn-consultation.md#codex-terminal-summary-629)
shows `Lookup complete. No match.` for a validated empty response and
stops on denial or required lookup failure.

The [terminal probe](../tests/scripts/probe-codex-summary.py) runs on native
merged-/usr Linux with Bubblewrap, GNU Screen and a reviewed native Codex
binary at `CODEX_BIN`. It reuses the [isolated hook fixture](codex-gateway-hook.md#native-installed-client-denial-probe).
Use a reviewed checkout. Only the two fixture hooks receive temporary
trust. All requests stay on loopback. Screen captures and synthetic inputs
live only in the temporary filesystem.

```sh
bwrap --unshare-net --die-with-parent --clearenv \
  --setenv PATH /usr/bin:/bin --setenv HOME /fixture --tmpfs /fixture \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib \
  --symlink usr/lib64 /lib64 --ro-bind /etc/passwd /etc/passwd \
  --ro-bind /etc/group /etc/group --proc /proc --dev /dev --tmpfs /tmp \
  --ro-bind "$PWD" /repo --ro-bind "$CODEX_BIN" /codex --chdir /repo \
  python3 -IB tests/scripts/probe-codex-summary.py /codex
```

At `4ddaaa6` the real terminal showed the following counts at completion.
The loopback receiver checked the exact original input once per turn
request and the absence of the summary from model input. The counts
exclude the client's automatic title requests.

| Case | Visible notices | Advisory worker launches | Turn requests |
| --- | ---: | ---: | ---: |
| Validated fixture task | 1 | 2 | 1 |
| Clarification requested | 1 | 1 | 1 |
| Service unavailable | 1 | 1 | 1 |
| Display disabled | 0 | 1 | 1 |
| Changed workspace binding | 0 | 0 | 1 |
| No all-ordinary permission | 0 | 0 | 1 |
| HTTP 503 then retry | 1 | 1 | 2 |
| Local MCP inventory continuation | 1 | 1 | 2 |

The [validated example](../tests/fixtures/ordinary-prompt-v1/validated.json)
uses a synthetic advisory worker. It handles one `prompt.describe` and
one `prompt.verify-delivery`, checking that the same example and input
return. The clarification case returns `ambiguous_target`. Other worker
launches fail intentionally. The probe checks the expected marker in
model context and keeps the example target and clarification reason off
the terminal.

Each temporary workspace gets its own private live view. The probe reads
the dashboard snapshot and matches each visible status and 12-character
turn reference to the hook events. Hiding the notice preserved both
context and monitor status. Neither unenrolled case produced events.
Each visible notice included the unknown lookup status. No notice or
lookup label appeared in the model input.

These observations cover the interactive display and local monitor
projection. They do not qualify domain validation, model inference,
approved suggestions, confirmed no-match, mandatory policy handling,
browser rendering or a production grant. The final screen does not
measure transient redraws.

## Evidence handoff

The operator supplies private regular JSON files (0600) in each directory
(0700). Use atomic replacement. Never copy credentials into snapshots.
Keep grants and evidence outside paths writable by untrusted clients.
All references below are opaque 64-character lowercase hex strings.
All times are UTC Unix seconds. The helper `digest` below refers to
[dashboard_events.py](../scripts/dashboard_events.py).

* `access.json` binds `scope = digest(str(resolved_checkout))`,
  `expires`, `views` and an explicit `references` list. Initial live
  permission covers only this checkout's bounded journal. Additional
  views are `memory`, `lessons`, `decisions` and `impact`. Remove
  permissions and dependent references together before withdrawing
  evidence. Remove the entire grant to stop all access. Supply a separate
  directory for each scope and never reuse it for another project.
* Pin `revision` in access for an authorized `snapshot.json` with that
  same revision, scope and observation time `at`. The operator binds
  all rows to the same project. Turn keys use `digest(scope, session,
  turn)` from the client integration. Imported `events` carry scope,
  session, turn, source, stage, at and optional sequence for repeats.
  Supply a validated lookup receipt for no-match. Diagnostics only
  describe operations. Keep separate source IDs for Git co-change and
  observed execution. Never use a Git match as a test result.
* The snapshot's `memory` and `lessons` arrays are current authorized
  projections from the capture and review owners. Each row has id, turn,
  source, revision and at. Memory adds kind, freshness and reason.
  Lessons add origin (turn A), outcome, review, constraint, capture,
  reviewed and recalled. The turn is B. Use null for absent dates.
  Supply optional opaque `validation_ref` and `review_ref` from the outcome
  verifier and independent reviewer. Grant both for display. Withdrawing
  either hides the row. The owner can supply current `eligibility` as
  `eligible`, `ineligible` or `unknown`. Omission means unknown. A positive
  status requires distinct references, a complete or recovered capture,
  a known constraint and dated approval. The dashboard cannot authenticate
  reviewers or grant access. Owners must validate these facts at publication.
  Add a `requires` list of dependent opaque grants on any row that
  must disappear with another source. Remove revoked rows and their
  dependent suggestions on refresh.
  Replacing the snapshot must be coordinated with the grant revision.
* For the selected decision, use `selected` with turn, task, decision and
  receipt. Supply [decision.json](decision-evidence.md) as the current
  private CLI profile. Pass `--verifier /absolute/path/cg-verify-development`
  at startup. The host calls only `--explain` and optionally `--status`
  for a separate `status.json` when `capture_status` is true in access.
  Both profiles must match the checkout. CLI display permissions and
  the dashboard reference list both apply. No export is performed.
* `learning.json` contains [learning-v1 input](learning-report.md) plus
  scope and at. QA supplies the independently frozen manifest digest
  as `frozen` and authorizes this exact report input by setting
  `learning_digest = digest(data)` in access. Replace or withdraw that
  permission when the cohort changes. Complete comparable observations
  show signed assisted-minus-control deltas.

See [sample()](../tests/scripts/test_dashboard.py) for the synthetic
wire format. The operator owns data selection and revocation. This
interface does not discover private databases or grant itself access.
The HTTP surface exposes only the static shell and authenticated
`GET /v1/scopes` and `GET /v1/snapshot/<scope>` with a bearer key.

## QA walkthrough · #634

Record the Git revision, client version, launch mode, scope, source
revisions, time, expected observation, actual observation and gaps for
each step. Retain redacted references only. Use separate authorized
pilot records and independent review for the real run.

1. Submit task A, reconcile the visible turn ID and timestamps with the
   private record. Retry and continue a tool call. Count summaries and
   solver invocations independently. Hide the display and repeat.
2. Verify A, interrupt capture and reconcile recovery with `--status`.
   Have the independent reviewer approve the lesson. Record its ID and
   constraints. Restart client and dashboard, then submit task B.
3. Check all five views against the current references, CLI and frozen
   report. Confirm the lesson on B and require separate evidence of use.
   Repeat the presentation. Confirm it counts once.
4. Deny a read, interrupt the source and restore it. Switch between two
   projects with the same filename. Withdraw the lesson and its dependent
   references. Inspect navigation, details and refresh for old data.
   Compare owner journals before and after viewing for unexpected writes.
5. Record signed time and usage differences only for comparable pairs.
   Leave missing observations unknown. Keep #634 open until both real
   tasks and the independent installed observations have been reconciled.

For development, set the [activation test variables](client-activation.md)
and build the binaries in [turn consultation](turn-consultation.md).
The browser check uses Node 22+ and installed Google Chrome. Set
`CG_DASHBOARD_BROWSER=1` for the final command to compare the rendered
decision with the real CLI and check withdrawal on refresh. Its synthetic
turn uses the fixture owner and receipt as session and turn inputs.
This does not establish a real client decision. The final
command requires Docker and the debug `cg-verify-development` binary in
`CG_EDIT_BIN`. Run only in the disposable test environment.

```sh
python3 -IB tests/scripts/test_dashboard.py -v
python3 -IB tests/scripts/test_dashboard.py --browser
python3 -IB -m unittest discover -s tests/codex-local -p 'test*hook*.py'
CG_485_STATUS_BIN="$PWD/tests/scripts/dashboard_operator_probe.py" \
  python3 -B tests/scripts/cognitive-test-host.py cargo test --locked \
  -p gateway-daemon --lib postgres_development_capture_is_pending_and_replay_safe
```
