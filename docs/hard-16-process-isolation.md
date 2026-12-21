# HARD-16 evidence matrix for HARD-11

[Issue #317](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/317)
contributes to [RC1 gate #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).
[ADR-025](adr/ADR-025-process-isolation.md) records the trust decision.

## Operator guide

Use a Debian-layout Linux x86-64 host with system Python 3, libseccomp2,
util-linux, coreutils and bubblewrap supporting --disable-userns. Run as
a non-root user with permission to create user, network, IPC, UTS and PID
namespaces. Test as the service account. Missing support blocks execution.
Do not enable privileged containers or disable host security controls to
work around a failed check.

For an offline MCP server, put this object in the pinned runtime's stdio
field and refresh the runtime pins through the existing admission flow.

```json
{
  "policy": "offline",
  "executable": "/usr/bin/python3",
  "arguments": ["/opt/cg/peers/lookup.py", "lookup"],
  "directory": "/",
  "environment": {}
}
```

Omitting policy selects offline. Supply an absolute regular script file
with immutable operator-owned ancestors. The first argument is the script,
without interpreter options. The remaining arguments are data. The working
directory inside the sandbox is always /. Supply an empty credential
environment. Never put secrets in arguments. Record and retain daemon
stderr with process and time metadata for launch, denial, readiness,
worker exit and stdio shutdown events. Child diagnostics are discarded.

Legacy peers with Python flags, native binaries, credentials, writable
state or network requirements need review before migration. Only a
reviewed host adapter may use `"policy": "trusted_host"`. This explicitly
retains direct execution, host filesystem and network access. Record the
executable, required destinations and authority in deployment review and
restrict traffic at the host. For example, the GitHub adapter requires
HTTPS to api.github.com on port 443. Never mark third-party code trusted
to restore compatibility. Unknown policy names and extra grants fail
admission. Rust callers must supply StdioConfig.policy explicitly.

## Threat model and limits

| Capability | Offline enforcement |
| --- | --- |
| Read | Read-only system interpreter, versioned standard library, x86-64 runtime library directory and one script mounted at /job.py. No host working directory, home, proc or credential store. |
| Write | Read-only root. Only supplied output descriptors carry results. Existing worker file and MCP framing limits apply. |
| Egress | Empty destination list. Private network namespace and no socket syscalls, including local sockets. No online untrusted profile. |
| Execution | Fixed isolated Python with site imports disabled. Native seccomp allowlist denies exec, fork, clone, namespace changes and new processes after bootstrap. |
| Resources | One job process, 64 descriptors, no core files. Worker CPU seconds, address space (16 MiB to 4 GiB), file size and wall time are bounded. MCP has 256 MiB address space, CPU seconds rounded down with minimum one, and call_timeout_ms as total peer lifetime. Maximum wall and CPU budgets are one hour. |
| Cleanup | GNU timeout kills the supervisor group. Bubblewrap parent death and PID namespace teardown cover shutdown and cancellation. |

Treat output as hostile. Resource limits apply per launch and do not cap
aggregate host load. Keep secrets out of the mounted runtime directories.
The host must prevent replacement of admitted files and dependencies.
The trusted profile has no OS isolation. Deployment egress restrictions
for trusted code remain an operator responsibility.

## Regression evidence

Run on the intended Linux host with the workspace toolchain.

```sh
cargo test --locked -p gateway-daemon --lib --test mcp_client --test worker_fabric --test offline_learning --test conformance_connector --test github_connector -- --test-threads=2
```

| Risk | Test |
| --- | --- |
| Unsupported namespaces | unavailable_user_namespace_prevents_bootstrap |
| Legacy or invalid trust | bounded_stdio_and_wire_limits_reject_unbounded_or_ambient_execution |
| Host paths, writes, sockets, exec, fork, peer cleanup | offline_stdio_denies_host_access_and_reaps_the_peer |
| Timeout, CPU, memory, output | bounded_process_limits_hung_cpu_memory_output_and_runtime_identity |
| Real pipeline | real_cpu_adapter_uses_governed_sources_separate_training_and_held_out_test |

Local qualification on Ubuntu under WSL with bubblewrap 0.11.1 and Rust
1.99.1 passed 281 tests with five ignored. Daemon formatting and Clippy
with warnings denied passed. The installed world scenario passed against
disposable PostgreSQL 18 with the explicit trusted fixture. Reproduce it
with Docker available and Linux checkout permissions and line endings.

```sh
CG_COGNITIVE_TEST_POSTGRES_IMAGE=postgres:18 python3 tests/scripts/cognitive-test-host.py -- cargo test --locked -p gateway-daemon --test complete_before_sessions installed_atomic_world_retains_three_same_source_objects_including_non_goal_data
```

Attach PR and CI run links and obtain Product, Architecture and QA/Security
review before release. Local qualification does not supply these approvals.
