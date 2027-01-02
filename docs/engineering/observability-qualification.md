# MCP observation qualification

Release status for [#397](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/397)
is **BLOCKED**. These measurements cover a native Linux development build.
Use the [operator instructions](forensics.md) and
[ADR-033](../adr/ADR-033-observability.md) for admission, ownership and rollback.

## Reproduce the comparison

On a trusted native Linux test host use an isolated checkout, a private
home directory and a draining stderr reader. Keep evidence outside the
checkout. Record the revision and binary hash before each series. The
[probe](../../tests/scripts/qualify_mcp_trace.py) creates its own temporary
files and launches a child without provider credentials.

```sh
set -eu
umask 077
git rev-parse HEAD
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
cargo test --locked --config profile.test.package.gateway-daemon.opt-level=0 \
  -p gateway-daemon --test local_mcp --test codex_isolation
sha256sum target/debug/cg-mcp
out=$(mktemp -d)
for n in 1 2 3
do
  python3 tests/scripts/qualify_mcp_trace.py target/debug/cg-mcp >"$out/$n.jsonl"
  sha256sum "$out/$n.jsonl"
done
```

Binary source `d98a662fcdea0b51783b025fa1487a960f4b8992`, binary SHA-256
`35ce63deb2063551e83b4e279f5ba1d9d2c934cf2114b92f5719d7da1e6bfd70`.
Probe revision `192ae00a78738f1616a3edfa025e6d860ca4d80d` changed the
checker only. Three runs exercised ten modes each. p95 values below are
microseconds per ping, with 100 pings in each run. Keep CPU, memory and
latency observations tied to this build and host.

| Mode | Run 1 | Run 2 | Run 3 | Method observations per run |
|---|---:|---:|---:|---|
| Disabled | 33.2 | 48.9 | 47.6 | None |
| Stderr | 51.7 | 44.7 | 50.6 | 203 complete pairs |
| Every fourth request | 34.4 | 36.0 | 35.9 | 50 complete pairs |
| Private mirror | 37.5 | 35.6 | 55.3 | 203 complete pairs identical to stderr |
| Blocked stderr | 37.9 | 34.7 | 34.1 | Incomplete, all 103 replies preserved |

Two of three earlier mirror probes lost events at 256 slots. At 512,
each healthy run matched every expected span. A blocked reader can still
lose events. Existing-file refusal, invalid directory, relative path,
full stderr and a file size limit exercise the other five modes. Relative
paths must fail at launch. No failure grants permission to repeat work.

## Reviewer checklist

- Check the exact revision, build flags, executable digest and all JSONL
  rows. Match each permitted launch against the normalized control. Review
  drops and timeouts separately. Keep missing terminal records unresolved.
- Require both HARD-01 disclosure checks in RC1. Verify permission withdrawal,
  foreign scope and private file controls. Retain sanitized counts only.
- Confirm independent audit, session and connector evidence for every
  claimed effect. Record unavailable model, consent and recovery paths as
  blocked. A matching timestamp or acknowledgement does not close a gap.
- Check the current integration revision, required CI, coverage, operational
  targets and reviewer decisions before release. Earlier runs cannot qualify
  a different revision. Retain restricted records under owner policy.
- Upgrade strict readers before enabling new spans. Start with one admitted
  local scope. Revert launch options if compatibility or loss checks fail.
  Evaluate external exporters separately after RC with bounded queues,
  explicit destination approval and disclosure review.
