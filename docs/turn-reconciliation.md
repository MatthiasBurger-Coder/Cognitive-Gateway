# Reconcile installed turn observations

For #591 use an independent test host to register every synthetic
submission before sending it. Keep the host ledger outside CG. Collect
receiver events separately. In particular a missing callback must leave
an unmatched ledger entry. For opt-out observe externally only.

Run `python3 -B scripts/reconcile_turns.py < observations.json`.
The operator supplies one object containing the independently recorded
arrays `ledger` and `receiver`. The [fixture](../tests/scripts/test_reconcile_turns.py)
shows the required cases and ordering. The matrix pins Codex 0.180.0
and Pi 1.10.0 on Windows, WSL and Compose. Codex uses exec and Pi
needs interactive, queued and print coverage. Record unsupported modes
as missing. Exit zero requires a complete consistent matrix.

Use lowercase 64-digit opaque hexadecimal turn IDs. Allocate distinct
host observation IDs for tool continuations and transport retries and
expect no additional logical result. Both sources must independently
bind the turn to the client, session, scope and policy. Use the same
canonical digest of that complete binding in both files. Use increasing
monotonic sequence ticks from one test clock, including the deadline.
Capture dispatch at the read port, decision at resolution, delivery at
the receiver and solver at the first accepted solver call. For a hit
observe a unique safe synthetic marker in actual solver input. Never
copy the prompt, paths or context into either file.

Record no-match and visible advisory degradation separately. For stops
record the reason and stop tick. Inject each fault separately, then
identify its fresh successful recovery by the prior host ID in after.
For deliberate missing or late callback probes expect a failed report.
Inspect both the failure and the fresh run. The report exposes counts
and missing matrix entries only.

This consistency check depends on independent trusted observations.
Synthetic fixtures cannot establish installed coverage. Preserve real
client, architecture and key user evidence for #475.
