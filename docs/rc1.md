# RC1 security release check v1

Decision for [HARD-16 #322](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/322),
pending Product Owner, Architecture and QA/Security review.

## Scope and trust

The only evaluated profile is `full`. It includes PostgreSQL, local inference,
offline workers and the model service. All P1 findings apply. Treat #365 as
P1 for this profile pending triage. No narrower profile or implicit exemption
is available. A P0 cannot be waived. P2 and P3 remain visible for review.
A failed mandatory regression or quality job always fails CI.

The [versioned matrix](../tests/scripts/rc1.py) maps the 2026-10-26 audit at
`8ad086774783fefe33e7c9bd0ad2447061810851` to #306 and its implementation issues.
Source lines refer to the audit tree. Resolve each fix to a full commit and
check ancestry in the candidate checkout. HARD-16 and the toolchain contract use the candidate itself.
The report joins all findings to the candidate SHA, workflow attempt URL,
UTC time and profile. Empty implementation and owner fields mean outstanding
evidence or appointment. The policy defaults to no authorized risk owners.

| Boundary | Threat and verification | Related work |
| --- | --- | --- |
| Secrets, permissions, consent | Disclosure, unsafe local files and forged approval. Require the credential corpus, ownership checks and replay rejection. | [Connector authority #223](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/223) |
| Runtime and persistence | Ambient credentials, resource exhaustion, sandbox escape, plaintext database connections and runtime DDL. Require bounded inference, isolation, TLS restart and migration role tests. | [Session recovery #271](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/271) |
| Transport and evidence | Late acknowledgments, oversized frames and tampering. Manifest rejection alone cannot close [#314](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/314). | [Transport recovery](hard-16-transport-acknowledgments.md) |
| Model service | External access, unbounded threads, lock contention and misclassified server errors. Track four independent [#365](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/365) rows. | [Live model scenarios #357](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/357) |
| Architecture and build | Core I/O, scheduling, retired dependencies, checkout drift and [Stable Rust #381](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/381). | [Building blocks](arc42/05-building-block-view.md) |

A source probe confirms only the reported pattern. Removing that pattern leaves
the finding reported. Closure requires a reviewed matrix change with a fix and
a named behavioral regression. Keep the stable compiler result for #381. Record the
reason and review of any P2/P3 deferral before promotion.

## Rust compiler contract (HARD-18, #381)

Only the latest stable Rust release is supported. Rustup selects `stable`.
Run `rustup update stable` before local checks and `docker build --pull .`
to refresh the `rust:latest` builder. Cargo manifests declare no fixed minimum.

Run `bash tests/scripts/check-rc1-toolchain.sh stable` with Clippy installed.
The CI job records the checkout, lockfile checksum, OS and compiler versions,
checks all targets, builds the workspace, runs domain tests and checks Clippy.
CI retains the log as `rust-stable-<sha>-<attempt>`. Use its exact compiler
release and checkout for replay. A missing or unsuccessful stable job blocks
RC1. `test_toolchain_contract` checks the README, Rustup channel, Docker
builder and Cargo manifests for conflicting version requirements.

## Operator checklist

1. Require `quality` and `RC1 security regressions` on protected branches.
   Protect changes to the workflow, inventory and policy through independent
   review. A normal PR can pass with known open findings. Its report still
   records BLOCK. A skipped, empty or failing named test cannot earn evidence.
2. Dispatch **Rust Quality** on the exact protected candidate with **rc1**
   enabled. Check the stable Rust job. The foundation shard supplies PostgreSQL
   migration and verified TLS evidence. Inspect all four quality shards.
3. Download `rc1-<sha>-<attempt>` and the matching quality artifacts within
   30 days. Archive them with the release. Verify the SHA, run URL, release
   mode, full profile, passing jobs, test evidence, residual risks and waiver
   dates. Reject missing artifacts, mismatches and BLOCK. Repeat after any
   change or expiry.
4. Record the implementation PR, run, Product Owner, Architecture and
   QA/Security decisions on #322. ELIGIBLE permits human review only.
   This workflow grants no deployment authority.

For a local diagnostic from a full Linux checkout with latest stable Rust, Python
3.11+, rustfmt, bubblewrap and Clippy installed, run
`python3 tests/scripts/rc1.py --run local --quality skipped --output /tmp/rc1.json`.
Expect failure because local execution lacks the CI quality result.
Use `python3 tests/architecture/test_rc1.py` for offline mutation tests.

## P1 waiver procedure

Appoint a human risk owner for a specific finding via a separately reviewed
change to [the policy](rc1-policy.json). Map its exact ID under `owners` to
the GitHub login. The owner approves a PR documenting compensating controls.
The approval body must contain a complete line of the form
`RC1 full HARD-17-bind YYYY-MM-DD controls text` with the exclusive expiry.
Record a matching entry under `waivers` keyed by that same ID. Include
`owner`, `approved` (UTC review date), `expires`, `controls` and `approval`
(the repository PR URL ending in `#pullrequestreview-<id>`).
The runner reads the review through GitHub CLI. An unavailable, dismissed,
future, expired, wrong-owner or mismatched approval grants no exception.
Review compensating controls again for each candidate.

## HARD-17 candidate evidence

The four historical source probes have been replaced by named HTTP boundary
regressions in `tests/local-model/test_ingress.py`. Each row requires the
reviewed implementation ancestor, its own successful test and the quality
result. All tests in that module must execute successfully. Keep the stable
IDs HARD-17-bind, HARD-17-threads, HARD-17-lock and HARD-17-status for policy
and evidence lookup. The live diagnostic tests and deployment limitations
are recorded in [RCA-365](incident-resolutions/RCA-365.md). The component
gate alone does not establish model qualification or production readiness.
