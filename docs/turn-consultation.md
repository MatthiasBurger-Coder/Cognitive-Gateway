# Human turn consultation v1

The [application service](../crates/gateway-application/src/turn_consultation.rs)
implements the shared read contract for [#588](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/588).
It uses the [#593 policy](../crates/gateway-application/src/edit_consultation.rs).
The installed Codex and Pi entry points, activation and independent solver
barriers require their own qualification under #589, #590 and #591.

## Host contract

1. Resolve the trusted client, session, project identity, enablement and
   admission before accepting input. Route explicit inspections through the
   [hook](codex-gateway-hook.md). Use the host event kind to exclude tool
   continuations. Never infer the event kind or policy from model output.
2. Keep one serialized `Turns` owner per live client session. Assign an
   opaque ID on human submission and reuse it for transport retries only.
   Include the admitted workspace, project, issue when known, revision,
   targets and policy. Outside a project use session scope and an explicitly
   opted-in external identity. Never send a project lookup for session scope.
3. The read port receives only the binding. Use current authorized facts or
   individually revalidated [lessons](engineering/lesson-reuse.md). Supply
   only permitted excerpts and opaque IDs. Mark stale, denied, disputed or
   revoked candidates withheld. A filtered empty hit stops as stale. Only
   an independently validated empty lookup can return a bound no-match.
4. Stage the unchanged instruction and exact serialized context separately.
   Recheck admission and eligibility in the host before staging. Confirm a
   visible warning for optional loss. Dispatch failure and denial always stop.
   The adapter enforces the deadline during I/O. The service measures elapsed
   monotonic time through staging and rejects late returns.
5. Start the solver once only on the fresh `Ready` return. Drop staged data
   otherwise. A retry cannot start another solver. A receipt records version,
   binding, status and evidence IDs. It confers no tool permissions. Keep
   [pre-edit refresh](edit-consultation.md) and consent checks separate.

A session retains up to 4096 turn fingerprints in memory. On exhaustion
stop and establish a new session. On restart retire the old transport
identity and reject its late callbacks. No raw prompt or excerpt enters the
receipt. Do not log request objects or serialize transport state.

Run `cargo test --locked -p gateway-application --lib turn_consultation`
to check identity, exclusions, scoped projection, staged delivery and
inclusive size and deadline limits. These are contract tests. Real client
ordering and absence detection still require installed observations.

## Codex question pilot

Use the [managed registration](client-activation.md) for a disposable
profile. Deploy [cg-turn](../crates/gateway-daemon/src/bin/cg-turn.rs)
beside cg-edit. Include its digest as `turn_engine` in the trusted release
file. Embedded hosts supply its canonical path and independent digest in
`Launch`. Keep executable selection outside the workspace specification.
On Windows repair earlier pilot registrations after reviewing the
PowerShell invocation. Use the same reviewed release for the launcher,
helper and private Rust engine. Keep credentials and live settings out
of these profiles.

The [host](../scripts/turn_supervisor.py) owns one `supervise(session,
git=absolute_git)` context per activated session. It submits questions
serially via `owner.submit(prompt, solver)`. The trusted local text-only
solver receives the actual verified provider request and returns text.
The host returns a scoped receipt on completion. Every question uses
a fresh ephemeral Codex exec process within that host session, including
identical follow-ups. No previous chat or context is replayed. Project
advice identifies current HEAD and binds the branch by digest. Outside
Git the only built-in fact describes the session boundary.

The host checks registration before each launch. Its loopback receiver
also checks that the current callback ran, its launcher succeeded, and
the current evidence appeared exactly once in the developer role via
`additionalContext`. It checks the original instruction independently.
An invoked dispatch failure records the observed child status. A missing
callback has no exit code. This pilot refuses tools and explicit inspections.
Use the existing [edit entry](edit-consultation.md) and
[inspection boundary](codex-gateway-hook.md) for those separate workflows.
Never use this test path as approval for interactive, resumed or production
traffic.

### Codex terminal summary (#629)

Keep the managed host's standard error visible in the terminal running
the question pilot. By default each completed submission prints one line,
for example `CG | Project facts delivered: 1. No suggestions reported.`
The host checks the original instruction and delivery to the provider
request before reporting a hit. The Rust engine currently supplies only
project or session facts. The count says nothing about whether the solver
used a fact. The receipt contains no typed recommendations or authorized
dashboard link. The summary omits identifiers, excerpts and prompt text.

Pass `show_summary=False` to `supervise(session, git=git, ...)` to hide
these lines. Omit the option to restore them. A validated empty result
prints `Lookup complete. No match.` Required lookup loss and denial stop
the turn. Optional loss keeps the existing staging warning even when
summaries are hidden. The warning is the only notice for that outcome.
Retrying the same turn ID adds no summary. An identical new question
gets its own line. Rendering runs once at host completion, outside the
provider request and tool handling.

Codex 0.180.0 can request a thread title after the answer. The host
returns HTTP 403 without calling the solver or changing the completed
turn when the metadata header and body agree on `thread_title`, the
tools list is empty and the response format matches the observed title
schema. This exception only affects attribution of the denial. A second
ordinary request still fails the turn. No title is generated.

To check the display, run the installed test below with
`Turns.test_questions_and_failures` and observe standard error. Compare
the hit, required outage, dispatch failure and no-match lines with the
test's solver counter. Run `Turns.test_terminal_summary` to check exact
output, retry suppression, denial and hidden mode. These observations
cover the supervising terminal only. Standalone Codex, the interactive
UI and Codex tool continuations remain unqualified.

Build `cargo build --locked -p gateway-daemon --bin cg-edit --bin cg-turn`.
Set the activation test variables, then run
`python3 -IB tests/scripts/test_turn_supervisor.py -v`.
To exercise the same cases inside the clean Compose home, set
`CG_ACTIVATION_SUITE=test_turn_supervisor.py` and repeat the activation
Compose command. These probes use fixed local replies. They verify the
selected client boundary without a model credential or external provider.

## Pi 1.10.0 managed question pilot (#590)

Use the isolated Pi activation profile from #592 with the same private
`turn_engine` and trusted host as above. Repair any earlier pilot registration
after reviewing the changed [extension](../scripts/activation_pi.ts).
Set `CG_ACTIVATION_CLIENT=pi`, `CG_PI_CLI` and `CG_NODE` to select the
installed Pi and Node paths for the same local or Compose probes.

* `owner.submit(prompt, solver)` runs one fresh Pi print command.
* `owner.interactive(prompt, follow_up, solver)` admits two human inputs
  in an isolated RPC session. It waits for Pi to acknowledge the first as
  started and the second as queued with `followUp`. Each has a separate
  host ID and decision. The host consumes events through `agent_settled`.
  Activate a new session when switching workspaces.

The extension reads the final user content at `before_provider_request`.
It adds the staged context to the system message for that request only.
The host checks the original user text, scope, callback exit and exact
delivery at its independent loopback barrier before invoking the local
solver. Omitting the extension can still send a request to the barrier.
That request fails closed. A disabled workspace starts no client.
An admitted optional read timeout must be classified by the trusted
lookup as `optional_unavailable` within the host deadline. An expired
host deadline or failed launcher always stops.

Tools are disabled. The test solver can request one unavailable read to
exercise Pi's native tool continuation. That continuation rechecks the
same delivery and never submits a new human decision. This pilot covers
managed RPC pairs and print with synthetic local replies only. Leave raw
TUI, steering, resumed sessions, live providers and production use disabled
for mandatory work pending separate qualification.
