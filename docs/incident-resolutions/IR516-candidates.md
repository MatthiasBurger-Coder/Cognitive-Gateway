# IR516 ordinary candidate integration

Baseline 38a200c6692256d3e712f209e0825aff0091854b. #516 and parent #514.
Scope covers two independently confirmed source causes. E-ve-1 and E-ve-2
(`gateway-daemon/tests/natural_language.rs` Replay, `cg-prompt.rs` main)
show synthetic success with no ordinary caller. E-ve-3
(`tests/scripts/qualify-natural-language.py` and `services/local-model/service.py` Registry)
shows the fixed legacy suite cannot qualify the new profile. No prior
runtime failure is assumed. Historical load errors remain unknown.

## Decision before implementation

Three independent read-only roles proposed S. Architect SA-C1–3, engineer
I1–3 and QA Q1–2 verified the above paths. All agreed after cross-check.
Scores in workflow order were 5454525 (90), 5543525 (88), 5454525 (90),
mean 89.3. Shared admission and a live gate give strong coverage and easy
rollback. Fresh capture adds effort and lifecycle complexity. The architect
and QA challenged reuse of expired facts. The engineer required distinguishing
a digest miss from a denied exact request. Keep these conditions in S.
All vetoed T (standalone qualification leaves no caller) and U (rewrite
schema and evidence cannot establish candidate provenance).

1. A. Isolate candidate suite and real Qwen qualification. Require bound
   artifact evidence and live inference in a disposable local environment.
2. B. Run held-out German and English prompts through the shipped Rust
   adapter and resolver. Require equivalent grounded tasks, both restrictions,
   question-only inspection and rejection of unsupported or invented meaning.
3. C. Opt in through private project admission on input digest miss only.
   Refresh input identity, recheck admission and expiry, expose bounded
   advisory data only. Preserve registered requests, fallback and inspection.
   Test the helper and hook. No session or permission. Disable by removing
   the optional profile. Full validated delivery remains #517–519.

Initial decision READY_FOR_IMPLEMENTATION. Gates 1–5 passed for this scope.
Repair budget three verification cycles per failed check.

## Verification on the #516 working branch

The original Qwen instructions failed the cold named-target case. Further
runs misclassified a pronoun and a missing target. Explicit contrastive
examples corrected these predictions without changing the suite answers.
A separate probe cut off a German qualifier and dropped a plural ending.
Examples with different nouns improved extraction. These tuned cases are
regressions. They do not measure accuracy on arbitrary natural language.

A. Isolated WSL2 Linux, Ollama 0.11.10, CPU, Qwen3 1.7B Q4_K_M.
The installed registry snapshot passed the six-case suite including a
repeated cold read. One measured run took 7.407 s cold and 0.571–0.780 s
warm per inference. The test registry and model volume were disposable.

| SHA-256 identity | Value |
| --- | --- |
| Model artifact | `f42932f659ba6dc704bef0c9fc374a891f1faf95eca05a4792c5f226c43c6171` |
| Runtime template | `7d324826d81029e9cc04696166b97b66637ec0178f32f85c8c56ab61dc4141a1` |
| Qualification binding | `4200c9b60c2a1787a80fca5f23366ae55be97fb241d9d4f5c2c4f6c11700bcd9` |
| Helper used for the credential regression | `98c651f8e4bdce4f579bfd5db51e5dcb42f63a33e19aae72d32a1a91514efc4f` |

B. `tests/codex-local/qualify_text.py` LiveCandidate exercised the hook,
real helper and real model with synthetic project aliases. It checked
nine positive proposals plus pronoun, ambiguity, extra action, invented
target, unsupported action, exact denial, expired evidence and absence of
a session. CandidateDown preserved guidance with Ollama stopped. Qwen
proposed inspection for a compound push request. The source check rejected
the additional clause. Canonical equality remains a component assertion
in `gateway-daemon natural_language`. The hook receives a summary only.

C. All three reviewers found a same-origin risk in the initial credential
selection. A hook-only marker now separates candidate credentials from
registered inference. The live test with working generic credentials on
the candidate origin returned no proposal. The same prompt with dedicated
credentials produced a proposal. All reviewers accepted the corrected path.
They inspected the diff and relied on the lead's observed runtime results.

Reproduce with `python3 tests/scripts/qualify-natural-language.py --ordinary`.
The registry owns runtime status. The template remains unqualified by design.
The test mapping does not activate the feature in an operator's workspace.

## Closure

The fresh-download qualifier on the working branch produced the same
binding and passed LiveCandidate (20.130 s) and CandidateDown (6.910 s).
This was a development run with local edits, not a release attestation.
The final per-case timing log addition was checked separately by Python
compilation and inspection of the observed sample fields. The manual
workflow was parsed locally. GitHub Actions was not invoked.

Current results supersede one earlier daemon suite failure and two hook
suite failures. `codex_verify.py run gateway-daemon natural_language`
passed 9 tests and `run-file tests/codex-local/test_gateway_hook.py`
passed 27. Python discovery passed 31 contract and 3 ingress architecture
tests. Targeted Clippy with warnings denied and rustfmt passed.

Gates 6–7 passed for A–C. VERIFIED for the advisory candidate path.
Remaining owner work under #514 includes independent whole-input validation,
lossless full-IR delivery and observation at the installed model receiver.
