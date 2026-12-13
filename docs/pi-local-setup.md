# Optional local Gateway profile for Pi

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
