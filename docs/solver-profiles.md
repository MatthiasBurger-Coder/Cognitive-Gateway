# Solver profiles

The operator command stores configuration in the existing scoped PostgreSQL
journal. It performs no inference. A configured profile still requires an
independent qualification and current session authorization. Session dispatch
is not connected to this command yet.

Build on native Linux with `cargo build --locked -p gateway-daemon --bin cg-solver-profile`.
Run as the coordinator with the migrated database connection supplied privately
in `CG_SOLVER_DATABASE`. Never pass a database password on the command line.
Restrict the connection to trusted operators. The scope argument selects a
journal and is not an authentication mechanism.

```sh
profile=target/debug/cg-solver-profile
"$profile" template project-a > proposal.json
"$profile" inspect project-a
"$profile" validate project-a < proposal.json
"$profile" activate project-a < proposal.json
"$profile" history project-a
```

The example writes a disabled first revision. For subsequent updates set
`expected_revision` to the latest revision from inspect. Keep the private
source document because readback omits secret references. Each invocation
loads the database again. A stale write returns exit 1. Read history after
an uncertain store result (exit 2) before deciding whether to retry.
History contains normalized accepted revisions with their SHA-256 digests,
revocation flags and the last 256 rejected activation fingerprints. The
64 KiB input limit applies before activation. Never embed credentials.

The template preselects Qwen3. To enable it replace the unset labels with
the exact variant, quantization and runtime identifiers, set a positive
memory limit in MiB, the context limit in tokens and the artifact file's
lowercase SHA-256. Use lowercase identifiers of at most 32 characters.
Only Pi and Codex origins are supported. Automatic mode defaults to one
attempt, local only, zero spend and no fallback. Two attempts require
automatic mode, explicit fallback and at least two candidates. The total
timeout is bounded by 300 seconds.

An external candidate requires `allow_external` and a binding such as
`{"kind":"codex_cli","provider":"openai","model":"test","executable_sha256":"…","secret_ref":1}`.
Replace the placeholder with the executable digest. The reference is a
positive numeric slot, never a secret. The configuration cannot authorize
a transfer or spending.

To revoke revision 1 run `"$profile" revoke project-a 1`. Revocation leaves
history intact and does not roll back to an older revision. For legacy
behavior activate the disabled template with the current expected revision.
To restore a prior configuration submit a newly authorized revision from
the original private document.

Run the executable race and restart checks only against a fresh disposable
database using `python3 tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --test solver_profiles -- --include-ignored`.
