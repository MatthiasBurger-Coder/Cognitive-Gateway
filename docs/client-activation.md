# Managed client activation

The [launcher preflight](../scripts/client_activation.py) owns a private,
per-user registration for the [Codex activation pilot](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/578).
Use a reviewed release of the launcher from a trusted absolute path.
Never resolve helpers through the workspace, its Git configuration or PATH.
The operator supplies the trusted native Codex CLI 0.180.0 executable and
[cg-edit](../crates/gateway-daemon/src/bin/cg-edit.rs) built from this release.
No live user settings, provider credentials or project files are imported.

## Trusted release

For CLI use, deploy client_activation.py and activation_hook.py together
in an operator-controlled release outside all workspaces and the private
registration. Put the reviewed native executables in bin/codex and
bin/cg-edit under that release. On Windows append .exe to both names.
The release must include activation-release.json with independent SHA-256
digests from the trusted distribution for those files and the Python
interpreter that starts the launcher. Replace every placeholder before use.

```json
{"codex": {"client": "<codex sha256>", "engine": "<cg-edit sha256>", "python": "<python sha256>"}}
```

A trusted embedded host can instead pass the same independent
`Launch(paths, pins)` via the launch keyword to install, activate and
preflight. Use absolute canonical paths for client, engine and python.
Never construct Launch from the workspace specification, registration
or client input. The private registration records the approved values
for comparison. Every activation verifies the release again.

## Install in a disposable profile

Create an empty private directory outside the admitted projects. On Linux
use mode 0700. On Windows use a user-owned directory with no write grants
to other users. Keep the launcher, executables and installation ancestors
under trusted operator control. Use fully resolved paths, including the
versioned executable behind any launcher link. Review a separate JSON
specification like the following. Substitute the absolute paths for the
current environment. Use the root of each exact admitted checkout or
worktree. Classify CG development as gateway.

```json
{
  "workspaces": [
    {"path": "/work/cg", "kind": "gateway", "scope": "project", "trusted": true, "enabled": true},
    {"path": "/work/other", "kind": "advisory", "scope": "project", "trusted": true, "enabled": false},
    {"path": "/home/operator", "kind": "advisory", "scope": "session", "trusted": true, "enabled": true}
  ]
}
```

With the client closed, run these commands from the selected directory.
Supply the reviewed workspace grants on standard input, limited to 64 KiB.
The CLI rejects an extra specification path or executable fields.
Use Python 3.11 or newer. On Windows substitute `py -3 -IB` and native
absolute paths. In PowerShell, pipe the specification with Get-Content -Raw.

```sh
python3 -IB /trusted/scripts/client_activation.py codex /private/profile install < /private/spec.json
python3 -IB /trusted/scripts/client_activation.py codex /private/profile status
```

The installer owns only `cg-managed-codex` under the profile. Reinstall
after updating one workspace's enabled flag. An excluded, untrusted or
unknown directory produces disabled locally without launching the client
or contacting CG. A disabled mandatory workspace cannot solve. An enabled
non-Git directory gets a fresh session identity without a project binding.
The launcher checks the directory and its direct Git marker only. It
does not search parents, enumerate home contents or copy project data.

## Diagnose and recover

The host enters `activate(home, client, cwd)` separately for each session
and rebinds on directory changes. It creates a clean profile and working
directory, verifies the pinned binaries, checks both actual Codex hook
registrations and their individual trust through `hooks/list`, and probes
the [installed helper](../scripts/activation_hook.py) and local Rust policy.
The profile exists only during this invocation. Workspace hooks stay
outside it. Startup reports **registered** after these checks. This status
does not establish assistance, provider delivery or authorization. The
independent [turn barrier](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/589)
must validate each live event. Until a guarded host is present, real hook
input stops with exit 2. A missing registration has no launcher exit code.
Direct unguarded client starts are outside this pilot.

On degraded startup, keep required work stopped. Verify the trusted
source, version, workspace identity and both registrations before changing
anything. After explicit review run `repair` in place of `install` with
the approved specification on standard input. Use the same procedure with the previous
reviewed release and its matching binaries for rollback. To remove the
registration use `uninstall` without a specification. Unknown files in
the managed directory prevent removal. No command rewrites unrelated
settings or project hooks.

## Pi activation

The [Pi pilot](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/592)
uses the same workspace specification. Deploy `activation_pi.ts` alongside
the launcher. Put the reviewed Pi 1.10.0 package with its dependencies in
`bin/pi` and Node at `bin/node` (`node.exe` on Windows). The release file
needs a `pi` object with the engine and Python digests, `node`, `client`
for `dist/bundle/cli.js`, `runtime` for the adjacent `cli-runtime.js`, and
`chunks` mapping every adjacent `chunks/*.js` filename to its digest.
Choose `pi` instead of
`codex` on all installer commands. The two registrations are independent.

Only `cg-managed-pi` belongs to the installer. The launcher checks
the [extension](../scripts/activation_pi.ts) and single registration
before invoking Pi. It disables automatic extension discovery, loads the
one managed extension explicitly, and confirms one session start with
an offline RPC state query. A missing, changed or duplicated extension
stops preflight even if MCP is healthy. Repair from the reviewed package
after verifying the new pins. Print, queued and interactive turn handling
require the [Pi barrier](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/590).

## Reproduce the checks

Set `CG_CODEX_CLI` to the native executable and `CG_EDIT_BIN` to the
directory containing cg-edit. Run
`python3 -IB tests/scripts/test_client_activation.py -v` in the repository.
For a network-isolated Compose profile on WSL or Linux, also set
`CG_ACTIVATION_IMAGE` to the reviewed local image ID including the
`sha256:` prefix for the [desktop client](desktop.md). Run
`bash tests/scripts/probe-activation-compose.sh`. This checks a clean
container home and mounted binaries independently of running services.
It does not qualify the production Compose transport.

For Pi set `CG_ACTIVATION_CLIENT=pi`, `CG_PI_CLI` to the JavaScript
entry and `CG_NODE` to the runtime. Repeat the same Python test command.
For Compose select the reviewed desktop Pi image ID. This test uses
the image's Node and Pi binaries and a fresh home without host credentials.
