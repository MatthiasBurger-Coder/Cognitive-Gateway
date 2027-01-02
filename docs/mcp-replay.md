# Local MCP lifecycle replay

The [#395](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/395)
[runner](../tests/scripts/qualify_mcp_replay.py) builds the two shipping
executables from a clean Git revision with locked offline dependencies.
It installs them temporarily in a private directory on native Linux.
The launcher identifies a synthetic Codex client and operator assignment.
No credentials, provider service or PostgreSQL selector are supplied.

From the clean checkout root run these commands. Keep stdout outside
the checkout as the revision-bound JSON record for
[#322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322).

```sh
python3 -B -m unittest discover -s tests/scripts -p test_mcp_replay.py
CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 python3 -B tests/scripts/qualify_mcp_replay.py
```

A successful run reports the revision, build command, executable and
fixture SHA-256 digests, expected codes, observed classifications,
event count and blocked cases. Failure returns a nonzero exit. The
runner discards raw frames and the private trace. No event is submitted
as evidence of a downstream effect.

## Checked paths

* The [stdio lifecycle](../tests/fixtures/local-mcp/lifecycle.jsonl)
  supplies discovery, an unsupported registry call and a ping. The runner
  uses the [forensic enrollment](../tests/scripts/qualify_forensic.py)
  for client version and scope. The late cancellation notification arrives
  after the reply and cannot exercise in-flight cancellation.
* A [local situation](../tests/fixtures/codex-v1/inline.situation.inspect.request.json)
  is installed as a scoped reference. A normal read succeeds. Changing
  the operating mode triggers `CG_POLICY_DENIED`. A foreign project gets
  `CG_SCOPE_DENIED` and no method events. Transport accepts even the denied
  replies. The runner compares all replies with tracing disabled, removing
  only the fresh transport correlation.
* The private segment must match stderr method events. Two fresh
  `cg-forensic` processes project the same immutable input identically.
  The runner reconciles each host request, parent, attempt, operation,
  timing and outcome. Revocation, wrong digest, foreign scope and client
  mismatch each require exit 2 with no case on stdout. The
  [negative controls](../tests/scripts/test_mcp_replay.py) exercise missing,
  conflicting, duplicate and altered events.

## Limits

The assignment binds the session and run references for correlation.
No live task session starts. Session consent, model failure, connector
timeout or uncertain delivery, actual cancellation and recovery,
natural-language handoff, installed client behavior and independent
effect readback remain blocked in this replay. See the separate
[ownership tests](observation-ownership.md) for the distinction between
acknowledgement and evidence. Full coverage and release qualification
remain with their existing gates.
