# Installed Codex input evidence

**Installed WSL passed 18/18** including [two matching components](#two-matching-components).
The earlier installed WSL run passed 16/16 with the [customer-search extension](#customer-search-modification) for
[#544](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/544).
The original [#519](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/519)
results below describe the earlier artifact-only matrix.

The original installation passed 13/13 after repair. See the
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
With `--installed`, the artifact cases use the existing admission and helper.
Each customer-search case uses a private copy of that helper and a fresh
service overlay. The installed admission and project aliases stay unchanged.
The three worker faults still substitute temporary commands. The outage
command runs the installed helper inside a network namespace. The default
comparison uses the private candidate except for the baseline case.

The [runner](../tests/scripts/qualify-ordinary-input.py) starts an ephemeral
read-only Codex process per prompt with a private Codex home, project MCP
disabled and a loopback Responses provider. The receiver records the first
request in memory. For the two [equal matches](#two-matching-components)
it uses the existing local `qwen3:1.7b` tag in that Docker runtime to
generate a reply. This requires Bash with TCP support in the container
and can evict the extractor from GPU memory. All other cases end with a
deliberate HTTP 400 before completion. No external provider is used.

The project hook command runs through a temporary Python launcher that calls
the checkout's `handle`. It observes Python subprocess launches and fingerprints
the helper's public projection before rendering. The baseline uses the installed
admission and helper and may write a synthetic focus record. The candidate
redirects the admission path to a private copy with the corresponding launcher
marker and freshly built helper. The model service, credential, overlay content
and production validation functions stay the same. Temporary files are removed
on exit.

Each validated task comparison requires one request containing only message items,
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

## Customer-search modification

For [#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
IR1, IR2, IR4 and IR6, the [runner](../tests/scripts/qualify-ordinary-input.py)
uses a separate temporary Codex home per customer prompt. Each capture has
one permitted service source, `customer-search`, two aliases and a ten-minute
validity window. The fixture retains the installed INSPECT shape and output
schema, replacing the target and recomputing the task pin. No sentence is
approved. The real local Qwen service supplies the proposal.

Tested [d072e49](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/d072e49db858779cfaf56842a12a633a1ff77876)
with local qualification changes on WSL2 Linux 6.18.33.2, Python 3.14.4,
Codex CLI 0.179.0 and Ollama 0.11.10. Codex and Qwen artifact and template
hashes match the [environment table](#candidate-and-environment). The installed
helper matches the candidate hash there and the hook matches the
[repaired installation](#installed-run-after-repair).

| Local file | SHA-256 |
| --- | --- |
| tests/scripts/qualify-ordinary-input.py | `2f7c30799ccc27e71dc77593af0de34b6a38d378bd84e175654b1103c9782206` |
| tests/codex-local/test_ordinary_input.py | `6dab63ad782f4b4f07952923ba57cc02ff44c9be9d269fbcaeb2fc5e055f66f2` |

An initial run during development at 11:31 UTC on 2026-12-24 matched all
cases but failed the temperature requirement. Qwen was already resident.
The three warm customer requests took 1613, 1486 and 1513 ms respectively.
The final runner puts German first so natural eviction gives a cold MODIFY sample.

**Installed run, 2026-12-24 11:38:16–11:39:08 UTC, exit 0, 16/16.**
Times run from Codex launch to the first loopback Responses request.

| Prompt | ms | First request |
| --- | ---: | --- |
| Kannst du die Suche in der Kundenliste beschleunigen, ohne die API zu ändern? | 4454 cold | MODIFY, preserve-api true |
| Could you speed up customer search without changing the API? | 1323 warm | MODIFY, preserve-api true |
| Please speed up customer search. | 1502 warm | MODIFY, empty inputs |

Each user prompt appeared once. The receiver observed version 1.0,
validated task schema 1.0, service ID `customer-search` and goal
`improve-performance`. Both restricted requests had one Boolean input.
At the hook, `prompt.describe` and `prompt.verify-delivery` were the only
observed operations for these prompts. Verification accepted the original
prompt and envelope. At the receiver, the complete public projection matched
the verified version and outcome for each case. Both languages yielded SHA-256
`b29231ca427393feab1285aa1e68ee3063548c7e2c1e3227706c3d191dd13e1f`.
The control yielded
`5ef2abdde52d5fb063a243e5f849aa7964795dd0f91b1d6bd9687c9d6e19327d`.

The original 13 cases retained their outcomes and validated hashes.
Warm INSPECT latencies were 1483, 1173, 1201 and 1311 ms in the order
shown in the [earlier run](#installed-run-after-repair). Question, ambiguity
and injection took 1058, 1085 and 984 ms. Stale scope and replay took
1068 and 967 ms. Outage, deadline, oversized reply and oversized input
took 538, 17532, 501 and 497 ms.

No private proof, session start, permission grant or action was observed
at the instrumented boundaries. The token scan found no match in receiver
inputs, CLI streams or temporary Codex files. The loopback provider ended
each request before completion. This run covers synthetic service evidence
and first-request delivery only. It does not establish downstream behavior,
all host side effects, Windows delivery, full CI or release readiness.

The [receiver regression tests](../tests/codex-local/test_ordinary_input.py)
passed 9/9. They mutate synthetic receiver messages, including a numeric
`1` substituted for Boolean `true`, and exercise failures even with a
matching projection fingerprint. The verifier reported zero previous failures.
These tests and the [candidate tests](../crates/gateway-daemon/tests/natural_language.rs)
are separate from observations at the installed receiver.

## Two matching components

[#545](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/545)
covers [#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
IR2–IR5. The [runner](../tests/scripts/qualify-ordinary-input.py) submits
“Kannst du die Suche in der Kundenliste beschleunigen, ohne die API zu ändern?”
in three fresh homes. The positive control has one matching service.
The other two captures each admit two distinct service sources with the
same German alias, permissions, relevance and validity window. Neither has
prior focus. The second reverses the source, basis and alias order while
keeping the task template fixed.

The [hook](../scripts/codex_gateway_hook.py) now places a fixed question
instruction outside the untrusted JSON for `ambiguous_target`. It asks for
one question in the user's language before any action, retaining restrictions
and withholding candidate details. The [hook tests](../tests/codex-local/test_gateway_hook.py)
and [receiver tests](../tests/codex-local/test_ordinary_input.py) exercise
the instruction and reject changed reasons, lost restrictions, a validated
selection, leaked IDs, session starts and missing or unrelated questions.

Tested [e5a4c39](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/e5a4c39f34e0d14a2813eb8c47ffd85e4d8732ce)
with local changes on WSL2 Linux 6.18.33.2, Python 3.14.4, Codex CLI 0.179.0
and Ollama 0.11.10. Codex, the installed helper (candidate row), extractor
and template match the [environment hashes](#candidate-and-environment).

| Local file or model | SHA-256 |
| --- | --- |
| scripts/codex_gateway_hook.py | `1b8d929e4b9f322000db0ca1b79d111b71398b06997a7be464de049738492f6b` |
| tests/scripts/qualify-ordinary-input.py | `4f09cd4b7c1f646fe9dc418f359487a53f1d22bfb776a16001020009d1be3522` |
| tests/codex-local/test_gateway_hook.py | `7c68c60118f5147a2ba710c9ea1b0ce55409bf79b0a1ea73c1db7c004c8cb08d` |
| tests/codex-local/test_ordinary_input.py | `8e924fb2ca1cb68724ce8dbf20aa801835835227445a01e92d8bd35e707e570d` |
| qwen3:1.7b reply model weights | `3d0b790534fe4b79525fc3692950408dca41171676ed7e21db57af5c65ef6ab6` |

The first matrix run at 14:14 UTC failed both new cases before completion.
The receiver counted an outline mention in project instructions as another
outline. Matching the complete header fixed the check. An exploratory
plain-text model call also returned a statement instead of a question.
The final adapter uses Ollama chat with the checked developer outline as
the system message and the exact user text, temperature zero, thinking
disabled and a 64-token cap. It supplies no tools. The receiver checks the
full input before forwarding those two messages. It returns the generated
text to Codex and compares the CLI's final message with that text.
The narrow German question check can reject valid paraphrases.

**Installed run, 2026-12-24 14:16:18–14:17:44 UTC, exit 0, 18/18.**
Times start at Codex launch. Temperature refers to the extractor.

| Case | First request | Through CLI exit | Receiver result |
| --- | ---: | ---: | --- |
| Single service | 8945 ms cold | — | Validated MODIFY, preserve-api true |
| Two services | 1436 ms warm | 10170 ms | clarification, ambiguous_target, preserve-api |
| Reversed | 8458 ms cold | 16946 ms | clarification, ambiguous_target, preserve-api |
| Inspect plan and rules. | 996 ms | — | unsupported_intent |

At the hook, each pair invoked only `prompt.describe`. At the receiver,
each request contained the original prompt once, the question instruction
and the complete matching advisory outline with intent `optimize`. Neither
order exposed candidate IDs or digests, a validated task, a permission grant,
a session start or a tool call. Both final Codex messages read

> Welche Komponente der Suche möchtest du optimieren, um die Geschwindigkeit zu erhöhen?

The unique match retained the [German control hash](#customer-search-modification).
The other 15 earlier cases retained their outcomes. The token scan found
no match in receiver inputs, CLI streams or temporary Codex files.
The local reply adapter omits unrelated Codex context. This demonstrates
the question with that adapter only. External assistants, Windows delivery,
unobserved host effects and full CI remain outside this run.

Focused verification passed 41 hook and 11 receiver tests. Verifier history
had five prior hook failures, most recently the canonical budget regression,
and zero receiver failures. The historical regression passed here.
