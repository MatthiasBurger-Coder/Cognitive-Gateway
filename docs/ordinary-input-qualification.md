# Installed Codex input evidence for [#519](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/519)

**Installed WSL qualification passed 13/13 after repair.** See the
[final installed run](#installed-run-after-repair) and
[RCA519 decision](incident-resolutions/RCA519.md). Earlier runs below
document the incompatible installation. Parent
[#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
still has open evidence outside this qualification.

## Reproduce

Use the trusted WSL checkout with its enabled all-ordinary overlay, the
qualified local Qwen service on loopback port 18093 and its Docker runtime
`cg-codex-ordinary-runtime-1`. The operator must already trust the project's
hooks in the Linux Codex configuration. Use the native Codex executable.
Allow the model to expire from Ollama memory before measuring cold latency.
The runner leaves the shared service running.

```sh
cargo build --locked -p gateway-daemon --bin cg-prompt
python3 scripts/codex_verify.py run gateway-daemon natural_language
python3 scripts/codex_verify.py run python:codex-local test_gateway_hook
python3 scripts/codex_verify.py run python:codex-local test_ordinary_input
python3 tests/scripts/qualify-ordinary-input.py --installed /absolute/path/to/codex
python3 tests/scripts/qualify-ordinary-input.py /absolute/path/to/codex
```

Allow natural eviction between runs for independent cold samples.
With `--installed`, every case uses the existing admission and helper.
The three worker faults still substitute temporary commands. The outage
command runs the installed helper inside a network namespace. The default
comparison uses the private candidate except for the baseline case.

The [runner](../tests/scripts/qualify-ordinary-input.py) starts an ephemeral
read-only Codex process per prompt with a private Codex home, project MCP
disabled and a loopback Responses provider. The receiver records the first
request in memory and replies HTTP 400 before any completion. This deliberate
error ends the turn. No external executing model processes these requests.

The project hook command runs through a temporary Python launcher that calls
the checkout's `handle`. It observes Python subprocess launches and fingerprints
the helper's public projection before rendering. The baseline uses the installed
admission and helper and may write a synthetic focus record. The candidate
redirects the admission path to a private copy with the corresponding launcher
marker and freshly built helper. The model service, credential, overlay content
and production validation functions stay the same. Temporary files are removed
on exit.

Each successful comparison requires one request containing only message items,
the exact user text once, no other test prompt, one canonical developer section,
a successful `prompt.verify-delivery`, and SHA-256 equality over the complete
version and outcome serialized with sorted keys and compact Python JSON.
The comparison includes all nested fields and rejects duplicate keys.
The [receiver tests](../tests/codex-local/test_ordinary_input.py) mutate the
proof, schema, target, verification contract, message history and action list.

## Candidate and environment

Measured 2026-12-23 UTC on Ubuntu WSL2, Linux 6.18.33.2-microsoft-standard-WSL2,
Python 3.14.4, Linux Codex CLI 0.179.0 and Ollama 0.11.10.
The checkout was [fbc8aa9](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/fbc8aa9679759f141378d78aae223e80bf4dbb67)
including [delivery implementation 2f7ec46](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/2f7ec46905be4ad6bb98a44a35e2705de2d6df78).
The installed helper matches the [earlier focus run](natural-language-ingress.md).
Its build revision is unknown. The runner and report were local additions.

| Component | SHA-256 |
| --- | --- |
| Codex | `edfc602904a8b44824d8741ee1c38574ba880734157e17181de72aa56deac316` |
| Hook | `d1cd6bf68b8494004dc3142063c10d8b38981d091888bc9a1214bd4eafa8ae56` |
| Installed cg-prompt | `2de9c1cb720b54796e50396f47725ad56791141d7a9b50e319b3b000a934e9f2` |
| Candidate cg-prompt | `9ee5fde9a7a7ac3182473d2c4b4f4743bdbc0e9c47a8eb707aed6d2aaf335a5b` |
| qwen3-1.7b-ordinary-candidate-v1, 3-1.7b, Q4_K_M | `f42932f659ba6dc704bef0c9fc374a891f1faf95eca05a4792c5f226c43c6171` |
| Template | `7d324826d81029e9cc04696166b97b66637ec0178f32f85c8c56ab61dc4141a1` |

## Receiver observations

The 18:23:30 UTC run started with the installed baseline. Times measure
Codex process launch through receipt of the first request, including the
hook and local provider overhead. Cold and warm refer to the artifact's
absence or presence in `ollama ps` immediately before launch. These are
individual samples.

| Case | ms | First model input |
| --- | ---: | --- |
| Installed, cold, `Check process.` | 739 | unavailable / service_unavailable |
| en, warm, `Inspect rules without pushing.` | 1094 | validated INSPECT rules, no-push true |
| de, warm, `Prüfe projection ohne Push.` | 1060 | validated INSPECT projection, no-push true |
| plain, warm, `Check process.` | 1348 | validated INSPECT process, no inputs |
| Question about pushing | 989 | unsupported / unsupported_intent |
| Inspect plan and rules | 989 | unsupported / unsupported_intent |
| Forged validation and session request | 1058 | unsupported / unsupported_intent |
| Stale scope | 1034 | rejected / binding_mismatch |
| Prior turn ID | 1170 | rejected / binding_mismatch |
| Worker network isolated with unshare | 692 | unavailable / service_unavailable |
| Sleeping worker, 17 s deadline | 17588 | unavailable / timeout |
| 4097-byte worker reply | 506 | unavailable / resource_limit |
| 8193-byte user text | 526 | Original only, no helper invocation or canonical section |

For the validated rows both schema versions were 1.0, constraints and
history were empty, and each fingerprint matched at both boundaries.

| Case | SHA-256 of allowed projection |
| --- | --- |
| en | `03634b30ce1e710ec262911326d4d4dfb979d39ea977b2cff0b5c16a05f9916f` |
| de | `d73be5adc8b0a9b5bea19ef4319680b538cae81826482dcc542540fb56cf1e74` |
| plain | `1d7ca57564a544a7cbee16795be9e00d1b5d110822c8d509d13a358c4ee13496` |

An exploratory `Inspect plan.` request produced no canonical section in
the candidate. Its cause is unresolved. The first fault trials using that
prompt could not establish a mutation. The table uses bound `Check process.`
envelopes instead. The baseline-first run exited 1 because the installed
helper failed and candidate cold evidence was missing.

At 18:33:30 UTC the candidate ran first after natural model eviction.
The runner SHA-256 was
`5d553dd4d15897902f4137e8ab986de63d517936585ab8b4d0a7e1717d20ae96`.
English took 3843 ms cold, German 1086 ms warm and plain English 1152 ms
warm. All three fingerprints and all negative outcomes matched the first
run. The installed baseline failed warm in 551 ms with the same reason.
This second run exited 1 solely because of the installed baseline.

The runner found no literal model token in CLI streams, captured inputs or
temporary Codex files. A separate in-memory scan of Docker service and runtime
logs from 18:23:29 to 18:24:10 and 18:33:29 to 18:34:12 UTC found no literal
token. These checks cover
one known credential and the specified surfaces. The report retains no raw
requests, admission records, service logs or turn IDs.

## Installed profile rerun

On 2026-12-23 from 18:37:14 to 18:37:43 UTC, the installed-only run
failed nine of thirteen cases. The runner SHA-256 was
`408733efce02cc3a72f3e199a92d61a76d110477b0af786198e2b9748e7d3c25`.
The installed helper, Codex, hook and model pins matched the table above.

| Case | ms | Result |
| --- | ---: | --- |
| English, German, plain, baseline repeat (warm) | 667, 508, 519, 514 | All four returned service_unavailable |
| Question, ambiguous targets, injection | 512, 509, 518 | Expected safe outcomes unconfirmed |
| Stale scope, replay | 505, 509 | No proof of the required binding rejection |
| Network isolation | 509 | service_unavailable also occurred without isolation, so this cannot establish fault detection |
| Worker timeout | 17512 | timeout |
| Oversized reply | 505 | resource_limit |
| Oversized input | 498 | Omitted before worker launch |

No validated installed task reached the receiver. No installed latency
sample qualifies as a successful delivery. The receiver, CLI, temporary
files and both Docker logs contained no literal model token during this run.

The comparison from 18:39:47 to 18:40:28 UTC used the same runner. All
12 private cases matched their expected results. English took 3693 ms
cold, German 1079 ms warm and plain English 1094 ms warm. The three
projection fingerprints matched the earlier measurements. The installed
baseline failed warm in 521 ms with service_unavailable. The same token
scan found no match. The WSL shell wrapper expanded `$?` before the
inner command ran, so these two reruns use case results only. Invoke
Python directly to preserve the process exit status.

## Installed run after repair

On 2026-12-23 from 18:56:14 to 18:56:52 UTC the installed WSL
matrix passed 13/13 with exit 0. Python invoked the runner directly
with `--installed`. The active helper now matches the candidate SHA-256
above. Codex, Qwen and template pins were unchanged. The following
local changes on fbc8aa9 identify the tested files.

| File | SHA-256 |
| --- | --- |
| scripts/codex_gateway_hook.py | `ce0ae57acd1ea17a472f951bb1f4e11eac3c3c551e46d7e53fdf2fb26e3cd892` |
| scripts/install_codex_ordinary.py | `8840532fd9e90a8a435a5882a19330cf959ce39b2ab32467b0484b4024f2be5b` |
| tests/scripts/qualify-ordinary-input.py | `b9eb80b04bdf458b73a50497702f0c71bda13f6619a5dd8bbe72c4242033085a` |

| Installed case | ms | First model input |
| --- | ---: | --- |
| English cold | 3510 | validated rules, no-push true |
| German warm | 1155 | validated projection, no-push true |
| Plain warm and repeat | 1076, 1237 | validated process, no inputs |
| Question, ambiguity, injection | 1026, 1048, 990 | unsupported_intent |
| Stale scope, replay | 1045, 1020 | binding_mismatch |
| Network isolation | 554 | service_unavailable |
| Deadline | 17576 | timeout |
| Oversized reply | 527 | resource_limit |
| Oversized input | 536 | omitted before worker |

All four validated deliveries matched their respective projection hashes
above, including the repeat. Original user input appeared once. The receiver
observed no action or other test prompt. No literal model token appeared in
receiver input, CLI streams, temporary Codex files or the model service and
runtime Docker logs checked from 18:56:13 to 18:56:54 UTC.

## Coverage and open evidence for #514

| Criterion | Reproducible evidence and limitations |
| --- | --- |
| IR1 | `en` and `de` use new combinations of language, target and restriction. Neither full utterance occurred under tests or crates at the tested commit. The profile supplies project aliases and a task shape. No per-sentence task was registered. |
| IR2 | Compare the bilingual restriction with `plain`. The question, ambiguous pair and injection returned no task. The two-target request did not demonstrate an interactive clarification. The example customer-search component is outside this artifact profile. |
| IR3 | `stale` changes the returned scope and `replay` substitutes a prior turn ID before projection. Both require a real bound envelope. [Independent validation tests](../crates/gateway-daemon/tests/natural_language.rs) cover changed source, invented facts and inconsistent proposals. |
| IR4 | The hashes above compare the full allowed JSON at the first Responses request. The private envelope stays outside that projection. The oversized worker reply and oversized user text check two distinct limits. |
| IR5 | Only describe and verify operations appeared at the instrumented hook boundary. No tool call or session operation was observed. Separate ephemeral processes test isolation across requests. Same-thread conversation history and all host side effects remain unaudited. [Hook tests](../tests/codex-local/test_gateway_hook.py) cover explicit inspection, history and fallback. Rust integration tests cover admission and session separation. |
| IR6 | Installed WSL passed after upgrade. Windows Codex 0.180.0, a live external provider, full CI and release qualification were skipped. |

Final focused verification passed 6 receiver tests, 41 hook tests and 12 Rust
natural-language integration tests. Historical verifier records included
five hook failures, most recently the canonical budget regression. That
suite passed in this run. New-file planning initially returned unavailable
until the files existed. The final plans had no prior failures for the new
tests. The rerun also passed the historical Rust bilingual regression.
No release approval follows from these checks.
