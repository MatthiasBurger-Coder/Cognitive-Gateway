# Pre-edit consultation for Pi and Codex

[Issue #479](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/479)
has a separate guarded Linux/WSL entry point for one Pi print or Codex
exec submission. Installed hooks, admissions and profiles stay unchanged.
Do not treat the standalone callbacks as mandatory controls. The
[ordering probe](engineering/advisory-receipts.md) demonstrates why.

## Try it in disposable clients

Start in a trusted checkout on Linux or WSL. Use Python 3.11+, Git, Cargo,
a trusted Pi CLI and a trusted Codex CLI on PATH. The Codex probe reads
the local model catalog from ~/.codex/models_cache.json. Use the actual
Pi executable, excluding any service wrapper.

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cg-edit-build}"
cargo build --locked -p gateway-daemon --bin cg-mcp --bin cg-edit
export CG_EDIT_BIN="$CARGO_TARGET_DIR/debug"
cargo test --locked -p gateway-application --lib edit_consultation
python3 -B tests/scripts/test_edit_consultation.py
python3 -B tests/scripts/probe-edit-consultation.py pi
python3 -B tests/scripts/probe-edit-consultation.py codex
# Absolute paths to the Pi JavaScript entry and native Codex ELF binary.
export CG_PI_CLI=/absolute/path/to/node_modules/.bin/pi
export CG_CODEX_CLI=/absolute/path/to/native/codex
python3 -B tests/scripts/test_guarded_edit.py -v
```

The [installed-client probe](../tests/scripts/probe-edit-consultation.py)
creates a temporary Git workspace, a private fixture admission, a real
[task snapshot](local-project-facts.md) and a loopback provider. It reuses
the ordering probe's disposable Codex trust override for that child only.
No model token or network model is required. The server verifies the
receipt in the first solver request and observes the file before and
after the tool request. A wrapper records the event name, tool, exit code
and synthetic file state. The probe checks an in-scope edit, a different
target, opaque shell calls and a failed refresh after a branch change.
Run the original ordering probe separately for the missing-callback control.

For a live model check, start a trusted loopback Ollama with `qwen3:1.7b`
and an 8192-token or larger context. With the CLI paths above set, run
`python3 -B tests/scripts/probe-qwen-edit.py pi PORT` using its HTTP port.
The disposable Pi home gets a private models.json pointing at the guarded
relay. The probe accepts only the exact synthetic one-line diff.
The `codex PORT` variant uses a local catalog entry for the CLI protocol
and a test-only converter for Ollama's chat API. It maps developer messages
to system messages and offers only apply_patch. This does not qualify
Ollama as a native Codex Responses provider.

## Guarded entry point

To make the separate command available across workspaces for your Linux
user, run the following from a reviewed checkout with a persistent Python
3.11+ interpreter. Keep ~/.local/bin on PATH.

```sh
/usr/bin/python3 -IB scripts/install-guarded-edit.py
cg-guarded-edit --help
cg-guarded-edit /private/task/profile.json "Describe the edit"
```

The installer copies the adapters into a private directory under
~/.local/lib and prints its exact location. It refuses to overwrite an
existing launcher. The command keeps the caller's working directory and
requires the explicit task profile described below. It does not replace
pi or codex, install global hooks, start a model service or grant access
to additional workspaces. To disable the command, verify the printed
link destination with `readlink ~/.local/bin/cg-guarded-edit` and unlink
that link. For upgrades install again from the reviewed revision.

The foundation CI job checks installation in a temporary home, a real
MCP receipt from the installed copy, the bridge suite and client-independent
guard checks. Run the installed-client probes separately on an equipped host.

Use [guarded_edit.py](../scripts/guarded_edit.py) with Linux Bubblewrap
and user namespaces, /usr/bin/node, /usr/bin/python3 and findmnt.
The [client launcher](../scripts/edit_client.py) runs Pi 1.10.0 or
Codex 0.180.0 with a private network, home and copy of only the named
targets. The only upstream route is a local socket to the supervisor.
The disposable Codex home pins the two generated callbacks by their
reported hashes. No installed trust or authentication state is copied.

Use one clean, trusted Git worktree with **exclusive writer access** for
the whole invocation. Concurrent writers are unsupported. Start with a
fresh [task admission](local-project-facts.md#refresh-at-task-start)
published from the correct existing client mapping. Do not substitute
the example admission for a real project. Create a private directory on
native Linux storage outside the checkout (0700) and a profile (0600).
The following is a template. Supply actual absolute paths, issue inputs,
session, a trusted local model and its HTTP port.

For a Windows checkout mounted under /mnt on WSL, Linux Git status alone
can exceed the five-second consultation budget. A trusted operator can add
`"windows_git": true` to the private profile for a primary checkout on 9p.
This opts into Git for Windows at `C:\Program Files\Git\cmd\git.exe` and
its configuration for both clean-worktree checks. WSL interop is required.
Verify that both Git installations agree on ignores and line endings.
The bridge checks the repository root and HEAD across hosts and stops on
failure. Other profiles continue to use Linux Git.

```json
{
  "kind": "gateway", "enabled": true,
  "client": "pi", "version": "1.10.0",
  "cli": "/absolute/path/to/node_modules/.bin/pi",
  "model": "local-model", "port": 11435,
  "repository": "/absolute/path/to/checkout",
  "admission": "/private/task/admission.json",
  "session": "pi-local-cognitive-gateway",
  "mcp": "/absolute/path/to/debug/cg-mcp",
  "engine": "/absolute/path/to/debug/cg-edit",
  "issue": "#479", "requirements": "r2",
  "targets": ["crates/gateway-application/src/edit_consultation.rs"],
  "excerpts": [
    {"target": "crates/gateway-application/src/edit_consultation.rs", "first": 1, "last": 20}
  ],
  "constraints": ["Keep inspection authority separate"],
  "tests": ["cargo test -p gateway-application --lib edit_consultation"]
}
```

For Codex use client `codex`, version `0.180.0`, its native executable
and an admitted Codex session. Its model slug must match a cached
freeform patch and unified exec entry. The supervisor forwards only
to the configured 127.0.0.1 port with no authentication header.
Pi needs streaming Chat Completions and Codex needs streaming Responses.
Use only a trusted local provider approved to see the user input, CG
evidence and selected source. Optional excerpts are appended as labeled
source data within the 8192-byte input budget. Otherwise include the
exact relevant snippet in your prompt. No shell or arbitrary read tools
are available.

```sh
python3 -IB scripts/guarded_edit.py /private/task/profile.json 'Describe the exact edits here'
```

The supervisor checks the actual solver request for the original input
and the exact current receipt in the system or developer role. It accepts
one operation at a time, verifies the corresponding callback and compares
the resulting bytes before forwarding another request. Up to 16 existing
tracked UTF-8 Rust files under crates/gateway-*/src are supported. Each
must have LF endings with a final newline, at most 1 MiB and the same
ordinary file mode. Supported operations are single exact Pi replacements,
Pi writes and one Codex update hunk with a unique old block and bare @@.
Unsupported responses, unexpected files or mode changes stop the run.

After the isolated client exits, inspect the combined diff on the
terminal. Type `APPLY` to authorize that diff only. Other answers discard
the proposal. The supervisor rechecks the clean base, profile, receipt,
original and proposed bytes, runs git apply --check, applies and reads
back the targets. No commit is created. If external changes race the
last check, inspect the checkout before restarting. No automatic rollback
over external edits is attempted.

## Ports and adapters

1. The [Pi extension](../examples/pi-local/cg-edit.ts) maps
   `before_agent_start` and `tool_call` into the same turn and tool inputs
   as the Codex `UserPromptSubmit` and `PreToolUse` callbacks. The isolated
   launcher passes absolute CG_EDIT_BRIDGE and CG_EDIT_PROFILE paths to
   Pi. The Codex adapter runs `python3 -IB scripts/edit_consultation.py codex PROFILE`
   with absolute paths and a six-second outer watchdog.
2. The [workspace bridge](../scripts/edit_consultation.py) accepts a private
   operator-owned profile outside the repository. See the [fixture builder](../tests/scripts/test_edit_consultation.py)
   for the exact fields. Use a separate directory per client and binding,
   mode 0700, with 0600 files. The trusted profile specifies issue,
   requirements revision, declared target set, constraints, tests and
   the admitted session. The user prompt cannot select binaries, policy,
   targets or admission. The gateway profile requires mandatory consultation.
   Other profiles require explicit advisory opt-in. Setting enabled to
   false suppresses MCP contact. Mandatory work then stops.
3. [cg-edit](../crates/gateway-daemon/src/bin/cg-edit.rs) adapts private
   JSON frames to the [Rust application service](../crates/gateway-application/src/edit_consultation.rs).
   The service compares the complete turn key and calls EvidencePort
   on a miss. The bridge answers the lookup with a scoped
   `cg_situation_inspect_v1` read of `cg-project-tests`. It checks the
   document against the pinned Git projection, provenance, scope and
   session. Only affected test roots, counts and evidence references are
   projected. No-match describes this test projection only.
4. The bridge removes the old session row before refresh. A private row
   contains the last turn identity, prompt digest and byte count, receipt
   key and bounded evidence for duplicate delivery. No raw prompt or
   authority is stored. The disposable client directory owns its lifetime.
   New inputs invalidate reuse. A changed hit is returned as feedback
   before retry. Failure after prior advice stops the proposed edit.
   Only optional response loss after dispatch can yield visible unassisted
   advisory work. Dispatch, denial and explicit inspection failures block.
   A receipt never grants permission to write.

The direct advisory probes also cover workspace opt-out, a missing MCP
executable and a lookup that stops responding after dispatch in each mode.
Pi print and Codex exec can hide UI notifications. For direct advisory
hooks run `python3 -IB scripts/edit_notice.py /private/task` in a visible
operator terminal, using the directory of the private profile. The
[listener](../scripts/edit_notice.py) prints a fixed warning to stderr
and acknowledges it over a private Unix socket before the hook can return
unassisted. No task data travels over the socket. Missing acknowledgement
stops the hook and invalidates the turn. Stop the listener with Ctrl+C.
For the same guarded pilot outside CG development, use a trusted private
profile with `"kind": "advisory"` and `"enabled": true` only after
explicit operator opt-in. The same supported repository layout, target
restrictions, admission and review still apply. Start the listener above
to allow visible unassisted work after a dispatched optional timeout.
The host verifies the warning path and absence of CG evidence before
forwarding the first unassisted request. It rechecks before each later
request, edit and publication. A changed consultation result stops the
submission. Mandatory profiles need no listener. Keep CG work on
`"kind": "gateway"`. A disabled guarded profile never launches the client.

For Tiny Swarm World, the advisory bridge also accepts the
[pinned Python test inventory](local-project-facts.md#tiny-swarm-world-test-inventory).
An edit under a configured module receives only that module's test root
and count. Edits to either root configuration file receive both counts.
The inventory does not establish that a test ran or a lesson was retrieved.

The [mode and failure table](engineering/advisory-receipts.md#consultation-policy-593)
sets inclusive limits of 8192 UTF-8 prompt bytes, 4096 serialized context
bytes and 5000 ms per consultation. The bridge calls the local Rust
policy before lookup and bounds waiting for the optional MCP reply to
two seconds. The supervisor measures the first consultation from callback
entry through delivery and revalidation, including serialization. Each
later solver request gets a fresh timed revalidation. Six-second child
watchdogs leave room to report the five-second failure. Rebuild cg-edit
and update the bridge together. An old binary fails closed.

The installed `test_solver_policy` cases above use both isolated CLIs,
their actual UTF-8 inputs and serialized receipts, and a controlled
supervisor clock for exactly 5000 ms and 5001 ms. The provider counter
must remain zero for each excess. Native scheduling at the exact
deadline and other client entry points still require qualification.

## Remaining boundaries

- The existing Git publisher requires a clean worktree. The guarded
  launcher supports consecutive edits to private copies before a single
  final apply. A new invocation on a dirty worktree stops. A different HEAD requires
  a newly published current admission. A fresh task profile must reflect
  changed issue requirements. This prototype does not poll GitHub.
- The prototype covers Pi edit and write plus Codex apply_patch for
  declared relative targets. Shell mutations and unknown tool formats
  are blocked. Pi's callback can withhold context and block tools but
  cannot guarantee zero solver calls after a failure.
- Host-side enforcement and delivery checks apply to this separate
  entry only. Native Windows, Compose, interactive and queued submissions
  and the
  [#588](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/588),
  [#589](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/589),
  [#590](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/590)
  and [#593](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/593)
  integration decisions remain open. The installed-CLI experiments use
  synthetic data and do not establish mandatory adoption.
