# Optional local Gateway profile for Pi

For the containerized Windows workflow see the [Docker Compose runbook](desktop.md).

Pi on Windows and WSL can connect to the same `cg-mcp` binary in WSL over
stdio. The optional profile uses the server name `cognitive_gateway_prod` and
its own Gateway admission and session. It can coexist with the existing
`cognitive_gateway` profile.

## Prepare a Gateway binding

The template uses the separate [Gateway admission from #437](../production/admission.json)
for the `pi-session-prod` session. Its launch arguments identify the checkout
at `/mnt/d/Projects/Cognitive-Gateway` in WSL. For another checkout, update the
paths in the launch arguments and the admitted repository path together. Use
absolute WSL paths for the binary, admission, cwd and repository, including
when Pi itself runs on Windows.

Review the admission template before installing it from a trusted checkout.
In WSL, create a new private location and substitute the printed absolute path
for the example's `--admission` value. Linux 9P mounts are refused.

```sh
dir="$HOME/.config/cognitive-gateway/pi-prod"
mkdir -p -m 700 "$dir"
install -m 600 production/admission.json "$dir/admission.json"
printf '%s\n' "$dir/admission.json"
```

The template pins the verified Pi MCP wire identity `pi / 1.10.0`. Use the
verified wire identity of your installed version. Before enabling the profile,
run `cg-local --check` in WSL with the arguments from `--client-name` through
`--session`. Expect `status: ready` and `session_id: pi-session-prod`.


## Load the profile in Pi

Copy the [example](../examples/pi-local/mcp.example.json) to `.pi/mcp.json`
at the checkout root, or merge its `cognitive_gateway_prod` entry into the
existing `mcpServers` object. Project configuration requires Pi project trust.

- **Pi in WSL.** Keep `command` as `/usr/bin/env`. Replace the binary
  placeholder with the absolute WSL path to the installed `cg-mcp`.
- **Pi on Windows.** Set `command` to `wsl.exe`. Prepend
  `["-d", "Ubuntu", "--exec", "/usr/bin/env"]` to the WSL `args` array
  (before `"-i"`). Use the distro that contains the binary and admission.

The `env -i` invocation clears the environment before Gateway starts. If you
use both launchers from the same checkout, install the entry in each
launcher's own `$PI_CODING_AGENT_DIR/mcp.json` (or `~/.pi/agent/mcp.json` when
the variable is unset). Merge it under `mcpServers` using the arguments for
that launcher. Keep the same name in one configuration location per launcher,
since project entries take precedence over user entries.

Set `enabled` to `true` when ready to connect. From the checkout root in
PowerShell or WSL, run:

```text
pi mcp list
```

Look for `cognitive_gateway_prod: connected` and the stdio command. The Windows
listing should show `wsl.exe … /usr/bin/env -i …/cg-mcp`, and the WSL listing
should show `/usr/bin/env -i …/cg-mcp`. Confirm that the arguments point to
the optional admission and session. In a running Pi session, run `/reload`,
then `/mcp` to confirm the connection and tool exposure.

Use Pi's `codemode` to discover the available read-only tools in the
`cognitive_gateway_prod` namespace on demand. The template gives those tools
`codemode` exposure and defaults every other Gateway tool to `hidden`. This
keeps Gateway input schemas out of routine model requests.

## Diagnose a failed connection or read

1. Run `pi mcp list` from the directory and launcher that failed. If the
   server is missing, check the launcher's effective agent directory
   (`$PI_CODING_AGENT_DIR` when set), the `mcpServers` wrapper, and project
   trust for `.pi/mcp.json`. Check for a project entry shadowing the
   user-level entry and confirm that the intended entry is enabled.
2. In an open Pi session, run `/reload` after editing configuration. Run
   `/mcp`, select the server, and inspect its state, tool exposure, stdio
   command, and stderr. Check the Windows WSL distro and the absolute WSL
   paths. The MCP connection can advertise tools with hidden exposure.
3. For an admission error, run the sibling `cg-local --check` with the
   server's launch arguments and the same clean environment. A healthy
   check prints `ready` and the effective scope and session. For
   `CG_INVALID_INPUT`, check the admission JSON, schema version, and
   resource envelopes. For `CG_SCOPE_DENIED`, compare the launch arguments
   and mapping for client identity, principal, repository, workspace,
   project, binding, and session.
4. For a read failure after a successful connection, compare the request
   scope to the effective scope and use the exact admitted reference,
   including its revision and digest. A successful admission check still
   requires a live MCP call to verify the data path.

## Reproduce a scoped read

From each launcher, run `pi mcp list`, then use Pi's `codemode` to call
`tools.mcp__cognitive_gateway__cg_situation_inspect_v1(request)` for the
default profile or `tools.mcp__cognitive_gateway_prod__cg_situation_inspect_v1(request)`
for the optional profile. Use the
[`situation.inspect` request fixture](../tests/fixtures/codex-v1/situation.inspect.request.json)
as the envelope. Set `scope` to the launcher's workspace, project, and binding
and copy the matching admission resource's complete `reference` object into
`input.situation.reference`. The resource IDs used below are `operator-smoke`
and `cargo-workspace`.

For a machine-readable trace, save the codemode instruction in a prompt file
and run `pi -p --mode json --no-session --no-builtin-tools --tools +codemode @prompt.txt`.
Pair the MCP `tool_execution_start` and `tool_execution_end` events by
`toolCallId`. Check the requested and returned scopes, `isError: false`, the
Gateway result's `status: "ok"`, and the session in the resolution trace.
For a Git-backed resource, check its provenance and pinned source revision.

## Windows and WSL verification for [#440](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/440)

Tested on 2026-12-13 with Pi 1.10.0, local Qwen, and the same installed WSL
`cg-mcp` build (`0.174-profile`) from both launchers. Windows used
`wsl.exe … /usr/bin/env -i …/cg-mcp` and WSL used
`/usr/bin/env -i …/cg-mcp`.

| Launcher | Pi server | Requested workspace / project / binding | Session | MCP tool | Discovery | Gateway status |
| --- | --- | --- | --- | --- | --- | --- |
| Windows | `cognitive_gateway` | `workspace-example / project-example / binding-example` | `pi-local-cognitive-gateway` | `cg_situation_inspect_v1` | Connected | `ok` |
| WSL | `cognitive_gateway` | `workspace-example / project-example / binding-example` | `pi-local-cognitive-gateway` | `cg_situation_inspect_v1` | Connected | `ok` |
| Windows | `cognitive_gateway_prod` | `cognitive-gateway-prod / main / pi-session` | `pi-session-prod` | `cg_situation_inspect_v1` | Connected | `ok` |
| WSL | `cognitive_gateway_prod` | `cognitive-gateway-prod / main / pi-session` | `pi-session-prod` | `cg_situation_inspect_v1` | Connected | `ok` |

Both default reads returned the requested scope and the admitted synthetic
`operator-smoke` resource (source `synthetic-operator-smoke`, revision `1`).
With all other launch arguments held fixed, `cg-local --check` rejected
binding `binding-440-mismatch` and session `pi-local-440-mismatch` in
separate runs. Each returned `CG_SCOPE_DENIED` and exit 2. Restoring the
default arguments returned `ready`, exit 0, and `mutations_enabled: false`.
Both launchers then passed the default MCP read and discovery checks.

The optional profile was enabled only in temporary launcher-specific agent
directories. Both optional reads returned the requested scope and
`workspace.cargo_member_count = 9` from the checked-in `cargo-workspace`
resource. The MCP response attributed the observation to
`git-cargo-workspace` at revision `b4bad6f7a9607740fd7fec67bf6b1f95d9928993`.
The nine entries were also verified in `Cargo.toml` at that revision.
