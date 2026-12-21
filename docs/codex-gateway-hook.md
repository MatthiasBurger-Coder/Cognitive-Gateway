# Explicit Cognitive Gateway inspections in Codex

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

On Windows, ensure `where.exe bash` resolves to the WSL launcher and the
default distribution has Git, Python and the project installation. Both
hooks start Bash so the Windows Store alias for Python cannot intercept
the command (exit 9009). Review changed commands again in `/hooks`.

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

Each profile is stored under `codex-inspections/<digest>/` beside the configured
operator admission. A change to that admission or the catalog sources invalidates
the lookup. Review changes before rerunning the installer. To revoke a profile,
remove its capability file from the active directory. Reinstallation recreates
all grants. The hook never installs profiles. Direct MCP calls still use the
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
