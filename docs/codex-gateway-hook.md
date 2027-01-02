# Cognitive Gateway in Codex

For the containerized Windows workflow see the [Docker Compose runbook](desktop.md).

For ordinary development follow the [project lifecycle](engineering/project-lifecycle.md)
and its [verification and delivery rules](engineering/project-lifecycle.md#verification-and-delivery).
Explicit inspections end at the current-turn hook boundary.

## Ordinary prompts

Before Codex starts work, the trusted `UserPromptSubmit` hook asks the local
`cg-prompt` helper to describe the current prompt. No prefix is needed.
The original prompt stays in the conversation. The executing model receives
a JSON outline and any verification history in one `additionalContext` event.
With the installed ordinary profile, a current, independently validated
canonical task can also appear in its own delimited section under the
[ordinary-prompt IR contract](ordinary-prompt-ir.md).

For an admitted `all-ordinary` turn with a canonical result, the project
hook also returns one top-level `systemMessage`. Codex can surface this
as a warning in the UI or event stream. For example, `CG | Task analysis
unavailable.` means the hook could not obtain the analysis. It says
nothing about whether memory matched. A verification history notice
means metadata was included in the model context. It does not show
that a check ran or that a recommendation was used.

In an isolated Codex 0.180.0 display probe, the interactive terminal
showed the synthetic message once. Neither `codex exec` nor its JSON
stream showed it. The probe supplied the field through a test launcher.
With and without the field, the question pilot rejected a subsequent
title request and retained the completed answer. This checks rendering
and request handling in isolation. Interactive
sessions still need end-to-end qualification.

Start Codex with `CG_CODEX_SUMMARY=0` to hide the extra status. Unset it
to restore the default. Existing warnings remain active. Replayed turn
IDs, tool calls and explicit inspections do not produce this summary.
The [managed question pilot](turn-consultation.md) has its own terminal
display and separate switch.

For example, `Integriere den UserPromptSubmit-Hook für #357 und teste ohne Push.`
produces the following baseline outline.

```json
{
  "action_cues": ["implement", "verify"],
  "topics": ["hooks"],
  "issues": [357],
  "constraint_cue": true,
  "negated_cues": ["push"],
  "question": false,
  "quoted_code": false
}
```

The local German and English vocabulary gives approximate cues. It skips
backtick-delimited code and can miss negations, quoted instructions or goals.
Use the original message to resolve ambiguity. The hook passes at most 8192
UTF-8 bytes over stdin. It excludes chat history and returns only labels,
flags and numeric issue references from this step. An unavailable helper,
invalid output or a worker timeout leaves ordinary work available.

### Project opt-in for free-form rewrites

With a private rewrite profile, `cg-prompt` also sends the current ordinary
prompt to the local Gateway model service on `http://127.0.0.1:18091/v1/infer`.
The request contains no conversation history. The usual credential filter
runs first. Keep secrets out of prompts. Budget up to 15 seconds for inference
and 17 seconds for the worker (six seconds without rewriting). The model
may need to reload after idle time. Timeouts and rejected proposals leave
the original request available.

For example, the model can add the following property to the outline.

```json
{
  "rewrite": {
    "goal": "Mache die Suchfunktion in der Kundenliste schneller.",
    "constraints": "ohne die API zu ändern"
  }
}
```

This text is untrusted. It may repeat arbitrary prompt content, introduce
mistakes or omit requirements. Check it against the original message before
acting. The helper checks model provenance, size, issue references, negative
action cues and the presence of the proposed restriction in the input.
These checks cannot establish meaning or grant permissions.

Use an isolated [model service](local-model-runtime.md) with its own registry,
loopback port 18091, `CG_MODEL_ROUTES=infer`, `CG_MODEL_ROLE=codex-rewriter`
and `CG_MODEL_SUITE=/models/suites/codex-rewrite-v1.json`. Install, test
and promote [Qwen3 4B Instruct](../models/qwen3-4b-codex-rewrite-v1.json)
using the [rewrite suite](../models/suites/codex-rewrite-v1.json).
Keep the service token in `rewrite/token` next to the admission file,
inside a private operator directory outside the checkout.

The opt-in file is `rewrite/enabled.json` (0600, directory 0700). It contains
`launch` (the resolved launcher option dictionary), `admission_sha256` (hex
digest of the admission bytes), and the pins `artifact`, `template` and
`system` from the passed qualification sample's `artifact_digest`,
`provenance.template_digest` and `provenance.system_digest` respectively.
All three pins include the `sha256:` prefix. Removing or renaming
`enabled.json` disables rewrites on the next prompt. A changed launcher or
admission requires a fresh opt-in. The hook never writes this file.

### Exact semantic admission

A mapping containing `natural_language` takes precedence over free-form
rewriting. Its operator-provided model credentials stay separate.

Only an admitted `natural_language` profile with the exact captured input
digest can also invoke `text.submit` for prompts up to 4096 bytes. The helper
sets `start_session` to false. It forwards only the operator's
`CG_MODEL_TOKEN_FILE` and `CG_MODEL_TRUSTED_ORIGIN` environment settings.
A validated interpretation adds the registered action, subject kind and
checked revision. Clarification and unverified outcomes carry no task.
No outline authorizes actions or creates an inspection marker.

### Canonical tasks for the installed ordinary profile

The private ordinary overlay binds interpretation to one `UserPromptSubmit`
event. A successful handoff includes the full versioned canonical task.
The helper rechecks scope, source, interpretation revision and task digest
without another model call. The binding stays private. A closed status and
reason describe failed or oversized delivery. The original request remains
authoritative for ordinary work. Historical verification data stays outside
the canonical task section.

## Explicit inspections

Use an explicit prefix from [AGENTS.md](../AGENTS.md)
for each inspection. The hook accepts the following complete requests. For the
last six, replace the example values with nonempty text. Keep the entire request
under 8192 UTF-8 bytes and omit secrets.

```text
CG: Prüfe die Architekturabhängigkeiten dieses Projekts.
CG: Architekturgrenzen {"architecture.rules":"gateway-domain darf weder gateway-daemon noch gateway-application importieren."}
CG: Prüfplan {"quality.gate-definition":"Rust-Formatierung, Clippy und Tests für alle Workspace-Crates prüfen."}
CG: Teststrategie {"change.summary":"Der Hook wählt einen Skill pro Anfrage.","acceptance.criteria":"Ein fehlendes Pflichtfeld muss die Anfrage stoppen."}
CG: Bedrohungsmodell {"system-context":"Lokaler Codex-Hook","data-flow":"Benutzereingabe an lokalen Planer, Rückgabe an Codex"}
CG: Servicegrenzen {"system-context":"Gateway mit lokaler Registry","service-candidates":"Planung und Katalogverwaltung"}
CG: Nachverfolgbarkeit {"requirements.set":"R1 fordert eine Sperre ohne Zustimmung.","evidence.records":"Der Test test_revoked_authorization prüft fehlende Zustimmung."}
```

The first command also accepts `CG: Abhängigkeiten` or
`Use Cognitive Gateway: Show workspace dependencies`. Task names are case
insensitive. Separate a task name and JSON with a space. Unrecognized tasks
after a recognized prefix are blocked. Other explicit phrasing relies on
AGENTS.md. A new turn requires a new decision.

## Verification during ordinary work

A trusted hook can suggest a verification plan when a normal prompt names
a unique Rust integration target, Python test module or project file. For
example, `Prüfe scripts/codex_gateway_hook.py` can recover the tests that
actually executed the hook. References to the local MCP server or transport
also map to `gateway-daemon local_mcp`. The lookup uses target identifiers or a
workspace-relative path. The hook does not submit prompts to PostgreSQL, run
tests or block ordinary work when history is unavailable.

For a file lookup, the planner also checks the last 16 non-merge commits
touching that path in local Git history. It skips commits affecting more than
64 paths. Up to five existing companion files appear in `review_files` when
they changed alongside the requested file in at least two commits. Files in
test directories win ties. The short commit IDs allow manual review. These
suggestions grant no authority to edit files or run tests and create no
database entries. Missing Git history leaves suite selection unchanged.

The verification planner resolves the installed `quality.verification-planning`
profile. Its INSPECT decision covers planning only. When the development task
independently authorizes testing, Codex can invoke the runner from the checkout.
The same commands are available for operators.

```sh
python3 scripts/codex_verify.py plan gateway-daemon local_mcp
python3 scripts/codex_verify.py run gateway-daemon local_mcp --for crates/gateway-daemon/src/bin/cg-mcp.rs
python3 scripts/codex_verify.py run python:codex-local test_gateway_hook
python3 scripts/codex_verify.py plan-file scripts/codex_gateway_hook.py
python3 scripts/codex_verify.py run-file scripts/codex_gateway_hook.py
```

The runner requires a trusted checkout and GNU timeout. Cargo integration
tests use a working offline dependency cache and targets matching
`crates/PACKAGE/tests/SUITE.rs`. Python checks use isolated Python 3 unittest
discovery in `tests/GROUP/test_NAME.py`. Each invocation has a 600 second
deadline and a 4 MiB limit on captured stdout. Python diagnostics go to stderr.
An empty, fully skipped or inconclusive run produces no verified result.

For Python, the runner collects workspace-relative path digests from Python
call events during the suite in the main interpreter thread. It samples up to
128 filenames and retains up to 56 digests. This is evidence of execution,
not a claim about assertion coverage. Imports before the suite, child processes
and other threads are outside the observation. The optional `--for PATH`
records a declared association for any existing regular workspace file,
including configuration and documentation. These associations never establish
execution. Use paths without symlinks, traversal or hidden components.

`plan-file` searches the latest eligible full run per suite for the path digest.
The result can be empty, unique or ambiguous. `run-file` requires exactly one
observed match and revalidates its reference before invoking the suite. A newer
run without that path removes the older association from this lookup. Source
changes still require a fresh verification. The verifier never executes commands
from memory. It matches one previously failed identifier in the chosen suite
using a literal Rust filter or a unique case-insensitive Python test ID.
Even after a focused pass or failure it runs the full suite. A missing test falls
back to the full target. A focused failure followed by a green suite is reported
as a conflict.

Full runs with matching test counts, summary and exit code create reference-only
CG-18 memory entries and CG-22 execution records. These refer to local Rust and Python
observations under the existing 90-day eligibility window. They are separate
from MCP session records. A verified failure means the runner observed a failed
test. It does not imply a verified diagnosis. The adapter assumes trustworthy
test code and toolchains. Data includes the target, counts, outcome, stdout digest
and optionally one failed test identifier and path digests. The database receives no raw logs,
source files or prompts. Admission, validation and indexing commit separately.
If indexing fails, the entry alone cannot influence the runner. A missing
verdict, zero tests or compiler error cannot produce a positive memory.

Exit codes are 0 for a successful plan or passing suite, 1 for a recorded
failure and 2 for an unavailable or inconclusive operation. Only the runner
records observations. Plain Cargo, unittest and inspection calls remain separate.

## Installation and trust

Use Python 3.11+ on Linux/WSL and the local installation from
[codex-local-setup.md](codex-local-setup.md). This adapter expects the
project's env -i launcher with sibling cg and cg-local binaries, and a
matching operator mapping. Verification history is optional and requires a separately
installed sibling `cg-verify` binary and [local PostgreSQL](postgres-compose.md).
Without it, use the native test commands.

To enable ordinary outlines, build the helper in a trusted Linux checkout
and set `CG_BIN_DIR` to the absolute directory containing the configured
`cg-mcp`. The helper must be a regular executable at its canonical path.
It and its parent directories must be owned by the operator or root and
must reject group and other writes.

```sh
cargo build --locked -p gateway-daemon --bin cg-prompt
install -m 700 "${CARGO_TARGET_DIR:-target}/debug/cg-prompt" "${CG_BIN_DIR:?}/cg-prompt"
```

The registered commands use a temporary Git shell alias to start at the
worktree root, including from subdirectories. Linux uses `python3 -I`.
On Windows install Git for Windows and the Python launcher. Verify that
`py.exe -3 -I -S -V` selects Python 3.11 or newer. Git's bundled shell
starts native Python without relying on the Windows Store alias.

Windows checks the turn marker locally before tools. For explicit prompts
it writes the marker before starting WSL. The default WSL distribution
must match the configured `wsl.exe --distribution` name, have access to
the same checkout and provide Git, /usr/bin/python3 and the project
installation. The Windows parent allows 21 seconds for the guest within
the 25-second prompt limit. Failed dispatch discards partial output and
returns exit 2. Optional lookup failures inside a working guest retain
their ordinary fallback.

### Diagnosing startup failures (#540)

The [shell launcher](../scripts/codex_hook_supervisor.sh) checks interpreter
availability. The [supervisor](../scripts/codex_hook_supervisor.py) runs the
dispatcher as a child with a 23 s prompt or 3 s tool deadline inside the
25 s or 5 s host limit. Only a successful child can return a JSON object
or an empty response. Review both scripts together with the hook commands.

On failure the host receives exit 2 and one bounded stderr line, even with
no application sink. For example, a dispatcher with unresolved merge markers
can report `cg_hook_v1 event=PreToolUse stage=dispatch reason=syntax exit=1 correlation=unavailable evidence=incomplete`.
The exit belongs to the stage shown. A missing interpreter or unobserved
exit has `exit=unknown`. An observed exit 124 alone never establishes timeout.
An exit 2 from the dispatcher may reflect an intentional policy refusal.
No child stderr, partial reply, path, prompt or event-supplied ID is relayed.

An authorized observer can attach this signal to the current scoped incident
as incomplete evidence for #526 and #485. The launcher has no trusted task
reference and writes no history. Keep host observations within the existing
retention and revocation boundary. A skipped hook, missing shell, external
kill or absent signal leaves a gap. Neither a gap nor a missing turn marker
establishes assistance, verification or permission to continue a blocked turn.

Run `python3 -B -m unittest discover -s tests/codex-local -p test_hook_supervisor.py`
to exercise the registered commands in disposable repositories. The parent
observes exit, protocol output, rejection and marker creation independently.
The POSIX interruption case observes the host process group. This fixture
cannot attest to a running Codex client's handling of protected effects.
After a failure restore the reviewed dispatcher, supervisor pair and
`.codex/hooks.json` together from the same trusted revision. Recheck both
commands and start a fresh turn. Never bypass the guard during recovery.

Check user-level hooks separately. A global prompt hook that excludes this
checkout should check the workspace path on Windows before starting WSL.
Review changed project and user commands in `/hooks` before relying on them.

Review the catalog, scripts and assignments before
installing. The installer issues seven local, single-step INSPECT grants.
It takes the repository, identity and scope from the configured admission.
It leaves the MCP server, original admission and session store untouched.

```sh
python3 scripts/install_codex_inspections.py
python3 -m unittest discover -s tests/codex-local -p test_gateway_hook.py
CG_TEST_INSTALLED_INSPECTIONS=1 python3 -m unittest discover -s tests/codex-local -p test_installed_inspections.py
```

Review both commands in [.codex/hooks.json](../.codex/hooks.json) and
[the Python hook](../scripts/codex_gateway_hook.py) before trusting
`UserPromptSubmit` and `PreToolUse` in [Codex /hooks](https://developers.openai.com/codex/hooks/).
Codex skips untrusted hooks. Start a fresh session in this trusted checkout.
Test the first example, then confirm that `CG: Ändere das README` is blocked
and ordinary prompts still work.

### Native installed-client denial probe

Run the [isolated probe](../tests/scripts/probe-inspection-denial.py) from a
reviewed checkout on a merged-/usr Linux host with Bubblewrap and a reviewed
native Codex CLI 0.180.0 binary. Set `CODEX_BIN` to its absolute path.
Only the fixture home receives trust for the two checked-in hook commands.
The fixture has a disabled MCP server, no grants and a loopback Responses
receiver. Its home and checkout disappear on exit.

```sh
bwrap --unshare-net --die-with-parent --clearenv \
  --setenv PATH /usr/bin:/bin --setenv HOME /fixture --tmpfs /fixture \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib \
  --symlink usr/lib64 /lib64 --proc /proc --dev /dev --tmpfs /tmp \
  --ro-bind "$PWD" /repo --ro-bind "$CODEX_BIN" /codex --chdir /repo \
  python3 -IB tests/scripts/probe-inspection-denial.py /codex
```

At `426fd91`, two turns with no installation and two with an inactive older
revision produced four fresh turn markers, zero receiver requests and one
operator warning per reason. Codex returned 0 for each blocked turn. The
separate diagnostic command returned 2 each time. An ordinary message
reached the receiver once without inspection approval. This covers denial
and ordinary availability. Successful planning recovery still requires a
qualified installation and reviewed current grants.

## What the decision covers

The installer snapshots the project agents, skills and processes in
`.codex/inspection-catalogs/`. It binds shared skills to one agent for this
runtime and adds [a read-only process](../operations/codex/catalog-inspection.feature)
with a pinned CG process digest. The five lifecycle definitions remain available
in the snapshot. No lifecycle state is advanced. The assignments are:

| Agent | Skills |
| --- | --- |
| system-architect | architecture-hexagonal, service-decomposition-bounded-context |
| tester | quality-architecture-validation, quality-testing-strategy, quality-gate, traceability-engineer |
| security-sandbox-engineer | security-threat-modeling |

Each complete set lives under `codex-inspections/<digest>/<generation>/`
beside the configured operator admission. The private
`active-<checkout-hash>.json` file selects one set for the checkout.
The installer command above is the operator's explicit approval to generate
all seven profiles for the reviewed admission, catalog and assignments.
Keep the checkout and private installation under operator control. Older
flat installations need a fresh reviewed installation. Ordinary profile
maintenance never runs this command.

The hook denies all seven inspections if any member is missing or changed.
Every denied turn still returns a bounded failure through the supervisor.
It writes no diagnostic history. To investigate a profile denial separately,
run this operator check with an existing private absolute diagnostics directory
(owner only, mode 0700) and the affected capability.

```sh
python3 -IB scripts/diagnose_codex_inspections.py quality.verification-planning --diagnostics "$HOME/.local/state/cg-diagnostics"
```

The check returns 2 for a profile denial, 1 for unavailable diagnostics and
0 for a matching complete set. It reports each reason once per project
binding and capability, storing only warning digests in private files.
Run it again after repair to verify the complete set and clear the incident.
The check never dispatches, approves or installs profiles. It cannot establish
service availability or successful planning.

A different revision can indicate changed admission bytes or catalog
sources. It does not establish why a revision changed. For missing or
unreadable inputs check the local launcher and file permissions first.
Review the current inputs and assignments, then run the installer. It
stages and verifies all profiles before replacing the active selector.
Verify recovery in the qualified installation with both commands and
inspect each request-specific planning result.

```sh
python3 scripts/codex_verify.py plan-file scripts/install_codex_ordinary.py
python3 scripts/codex_verify.py plan-file scripts/codex_gateway_hook.py
```

To revoke the set remove the checkout's active selector. Removing one
capability also disables the entire set. Keep the installer stopped during
revocation. For rollback restore the reviewed source and assignment inputs,
then use the installer to regenerate and verify the set. Never copy old grants
to a new key. The hook never installs profiles. Direct MCP calls still use the
original MCP admission. The separate profiles are for the Codex hook.

The hook checks the input fields for presence and shape. It passes the selected
command to local cg plan after cg assess and compares the proposed plan with the
registered plan plus the exact command text. User JSON stays in the user message.
It is neither evaluated by the gateway nor copied to developer context. The
profiles assume the input availability checks performed by this adapter and
must only be used with this adapter. Approval covers analysis of supplied data.
It does not certify evidence, execute tests, change source files or authorize
a release.

The hook runs cg-local capabilities.resolve and context.compile against the
selected immutable profile. After ALLOW, dependency, boundary and verification
planning requests also receive direct internal Cargo dependencies from ordinary
[dependencies] tables in explicitly listed crates/* manifests. Dev, build and
target-specific dependencies are excluded. Codex produces the analysis.

An empty marker under target/codex-gateway uses hashed session and turn IDs.
PreToolUse rejects subsequent tool calls for marked turns. Markers contain no
user text and can be removed between sessions. This local workflow relies on
trusted checkout files, intact markers, Codex hook coverage and successful
hook dispatch. Keep ordinary OS and Codex permissions in place.
