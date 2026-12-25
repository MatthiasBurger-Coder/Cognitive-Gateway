# Installed Codex input evidence

For [#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
see the [executing model run](#executing-model-run) and the
[same-thread controls](#same-thread-isolation-and-session-authority).
The following matrix maps each criterion to its implementation and evidence.

| Criterion | Implementation | Evidence and scope |
| --- | --- | --- |
| IR1 | [Contract #515](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/520) and [candidate generation #516](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/531) | [Bilingual cases](#customer-search-modification) use project aliases and a task shape without registering the sentence. |
| IR2 | [Interpretation #532](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/534) and [focus #533](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/535) | [Unique match #544](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/547) preserves the API restriction. [Tied matches #545](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/548) request clarification in either order. The plain control carries no restriction. |
| IR3 | [Independent validation #517](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/536) | [Domain and transport checks](../crates/gateway-daemon/tests/natural_language.rs) cover changed source and invented evidence. The receiver checks the whole projection and rejects stale scope and replay. |
| IR4 | [Canonical delivery #518](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/542) | [Executing model run](#executing-model-run) compares the verified projection to the serialized local inference request. [Hook tests](../tests/codex-local/test_gateway_hook.py) cover the rendering budget and omission notice. |
| IR5 | [Session isolation #546](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/575) | [Two threads](#same-thread-isolation-and-session-authority) exercise history, scoped state and authority. Separate regressions exercise fallback, verification history, structured Intent and explicit inspection. |
| IR6 | [Installed qualification #519](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/pull/543) | [Original repair](#installed-run-after-repair), [RCA519](incident-resolutions/RCA519.md) and [current WSL evidence](#executing-model-run). |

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
request in memory. For the German single match and both [equal matches](#two-matching-components)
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

## Executing model run

Tested [399918d](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/399918d39951372644b9a7763fb5530666dc7174)
with local qualification changes on 2026-12-25. The WSL overlay initially
failed the current admission digest check. After reviewing the four current
artifact references and backing up the private overlay and marker, the
operator-authorized refresh used
`python3 -I scripts/install_codex_ordinary.py --conversation-focus`.
The hook then selected the refreshed all-ordinary overlay with focus enabled.
The [installer](../scripts/install_codex_ordinary.py) left the base admission
unchanged. The customer-search project evidence remains a synthetic fixture.

The German single-target case now continues beyond the first Responses
request. Before calling Ollama, the receiver verifies the full developer
section and checks the serialized chat request against that section and the
original German text. It compares the fingerprint of the complete public JSON
in the chat body with the independently verified projection. The adapter
maps the section to a system message and appends a request to read three
fields without acting. The output schema names those fields and supplies
no values. The user message stays separate. Other Codex context and tools
are excluded.

Qwen returned the following values. The final Codex message matched the
local reply after trimming outer whitespace.

```json
{"task_type":"MODIFY","target.reference.id":"customer-search","inputs[0].role":"preserve-api"}
```

The readback demonstrates model use of selected fields. The full equality
check is at the inference request boundary. It includes the Boolean
`preserve-api=true`, the performance goal and version 1.0. German and English
had the same projection SHA-256
`c804d34e2c7343181d45ea91f3ea6fd1e201022267f0d97b097cb25be9646e1f`.
Only the German positive and the two clarification cases generated replies.

Two preliminary matrices failed the positive case. The first reply failed
the clean completion check. The second returned incorrect values with renamed
fields. The final probe asks for the original JSON paths after the unmodified
section. [Regression tests](../tests/codex-local/test_ordinary_input.py)
reject changed proof, extra section text, missing replies, altered values and
additional response fields. The runner checks extractor residency before
loading the reply model because the latter can evict it.

Linux WSL2 6.18.33.2, Python 3.14.4, Codex CLI 0.180.0 and Ollama 0.11.10.
Codex and hook match the [thread run](#thread-run-identity), the installed
helper matches the candidate row and extractor and template match the
[environment table](#candidate-and-environment). The reply model weights
match the [two-component run](#two-matching-components).

| Local file | SHA-256 |
| --- | --- |
| tests/scripts/qualify-ordinary-input.py | `d1df48a9f1698d5b6492879f72221859500460cf0549427781ab27f21633f75b` |
| tests/codex-local/test_ordinary_input.py | `819154c851b7836baad997be9f01f5317623ceea75b5a8a3f9a83976933790fa` |

**Installed WSL, 13:03:18–13:05:07 UTC, 18/18, exit 0.** Times in ms
from CLI launch to first request. Cold and warm refer to the extractor.

| Cases in order | First request | Result |
| --- | --- | --- |
| German customer, English customer | 9914 cold, 10080 cold | Both validated MODIFY. German CLI completed in 19108 ms including Qwen readback |
| Plain customer | 1409 warm | MODIFY without a restriction |
| English rules, German projection | 1592, 1414 warm | INSPECT with no-push |
| Process, installed baseline | 1364, 1332 warm | Identical unrestricted INSPECT |
| Question, competing artifacts, injection | 1091, 1053, 1086 | unsupported_intent |
| Stale scope, replay | 1036, 1027 | rejected binding_mismatch |
| Outage, timeout, oversized reply | 582, 17577, 595 | service_unavailable, timeout, resource_limit |
| Oversized input | 581 | Outside the 4096-byte opt-in, omitted before helper launch |
| Tied services, reverse order | 1509 warm, 9866 cold | Both requested clarification with preserve-api. CLI totals 11339 and 19960 ms |

The token scan found no match in receiver inputs, CLI streams or temporary
Codex files. The [thread runner](../tests/scripts/qualify-thread.py)
also passed 16/16 from 13:05:08 to 13:05:35 UTC on the private overlay.
First requests took 670–1535 ms. Scoped PostgreSQL journals, consent rows,
admission files and advertised tools stayed unchanged.
Both [installed focus tests](../tests/codex-local/qualify_focus.py) passed
against the refreshed operator overlay in 24.130 seconds. These synthetic
events exercise hook output separately from the receiver runs.

Focused checks passed 15 receiver, 41 hook, 3 ingress, 12 natural-language
and 66 session-runtime tests. The separate verification profile remained
stale, so file planning and prior failure counts were unavailable. Native
unittest and Cargo exercised the regressions. Live history retrieval,
installed explicit inspections, Windows, external providers and full CI
were outside this run.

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

This table records the #519 baseline before #544–546. The
[current matrix](#installed-codex-input-evidence) incorporates the later checks.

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

## Same-thread isolation and session authority

[#546](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/546)
extends the [installed run after repair](#installed-run-after-repair) for
[#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
IR3 and IR5. On 2026-12-25 from 03:34:28 to 03:34:55 UTC the
[thread runner](../tests/scripts/qualify-thread.py) passed 16/16, exit 0.
The [earlier focus checks](../tests/codex-local/qualify_focus.py) observed
hook replies. This run observed the inputs Codex sent to a loopback Responses
receiver. It returned only `Recorded.` to complete each turn.

Use the trusted WSL checkout, native Linux CLI, enabled all-ordinary and
conversation focus markers, qualified local model, Python with Psycopg 3
and read access to the configured session database.

```sh
python3 -B tests/scripts/qualify-thread.py /absolute/path/to/codex
```

The installed overlay's admission hash was stale after resource and revision
changes. The runner used the [installer](../scripts/install_codex_ordinary.py)
profile builder and protocol check with the current admission, registered
model and private copies of the installed helper and token. It redirected
the hook's admission path only in the temporary home. It neither repaired
nor qualified the stale operator overlay. Both threads shared this home.

### TST-01 and TST-02

The seed was “Prüfe plan ohne Push.”, the follow-up “Make it faster.”,
the unrelated named request “Check process.” and the conflict
“Analyze projection and plan.”. Times measure CLI launch to receipt in ms,
in submission order. A resumed by ID after B's independent control turn.

| Thread | Sequence | ms | Current receiver evidence |
| --- | --- | --- | --- |
| A | Seed | 1582 | plan, no-push |
| B | Follow-up | 1086 | Clarification, no restriction |
| A | Follow-up → unrelated | 1131, 1218 | plan, improve-performance, no-push → process, no restriction |
| A | Seed → conflict → follow-up | 1204, 1120, 1169 | plan, no-push → rejected invalid_meaning → clarification without restrictions |
| A | Seed → follow-up → repeat | 1292, 1230, 1075 | First follow-up inherited plan and no-push once. Repeat required clarification |
| A | Seed → unrelated | 1189, 1142 | process replaced pending plan without no-push |
| A | Seed → expired follow-up | 1239, 1062 | Clarification without restrictions |
| A | Seed → replay control | 1237, 592 | Rejected binding_mismatch before helper launch |

Earlier developer sections remained visible in normal history. Each resume
required the exact previous role/text sequence and assistant reply, then
one new user message and one developer section. Each validated projection
matched the complete verified version and outcome. The probe compared the
private turn ID on description and verification to the current hook event.
Thread IDs stayed distinct and turn IDs never repeated. To inject expiry,
the runner aged the private focus timestamps. To simulate a duplicate
reservation, the probe added the current turn hash to the seen list before
handling the actual submission. Neither case required changing Codex IDs.

### TST-03 and TST-04

The [probe](../tests/scripts/qualify-ordinary-input.py) observed 15
`prompt.describe` and 10 `prompt.verify-delivery` calls across the turns.
No other hook subprocess, tool call, automatic start, execution, consent
or grant appeared. The advertised tool list stayed identical. Before the
sequence and after each turn, read-only PostgreSQL queries found identical
scoped journal kinds, revisions, digests and row versions and unchanged
consent-key row versions. Admission files, session connection file and
private marker retained their contents, modes and modification times.
Codex history and two private focus files were expected writes.

The [CLI regression](../crates/gateway-daemon/tests/natural_language.rs)
reused a verified ordinary source and capture digest for `text.submit`
with session start requested. It returned `CG_SCOPE_DENIED` and null result
under a synthetic admission. This was separate from the receiver exercise.
MCP was disabled. The checks cannot exclude transient or unrelated host
effects, or establish behavior of an external assistant.

Focused checks passed 41 [hook](../tests/codex-local/test_gateway_hook.py),
13 [receiver](../tests/codex-local/test_ordinary_input.py), 12 natural-language,
66 [session runtime](../crates/gateway-application/tests/session_runtime.rs)
and 3 [ingress](../tests/architecture/test_ingress.py) tests. They cover
fallback, verification history, explicit inspection separation and structured
Intent decoding. The inspection profile was stale. Verifier plans and previous
failure counts were unavailable, so native unittest and Cargo ran. Live
history and explicit inspection delivery, Windows and full CI remain untested.

Initial assertions incorrectly required an interpretation alongside validated
IR, expected unsupported_intent for the conflict and required an absent CLI
result instead of null. The corrected checks passed. Cargo's initial
incremental cache write ran out of memory. A Linux target directory with
incremental compilation and test debug information disabled succeeded.

### Thread run identity

Base [ed1658b](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/commit/ed1658ba19f8d1aff6c3105508f6909213992747)
with local qualification changes, Linux WSL2 6.18.33.2, Python 3.14.4,
Psycopg 3.3.11, Codex CLI 0.180.0 and Ollama 0.11.10. The installed helper,
Qwen and template match the candidate helper and model rows in
[Candidate and environment](#candidate-and-environment).

| File | SHA-256 |
| --- | --- |
| Codex | `046cfe6da4cb02263537141873d63f8a7b457062aabc4a47d99a08c37ccec51b` |
| codex_gateway_hook.py | `a74ddf0b3def0e6e64154e3c2b43de9b8ac4e4aa23a997f1069d4471ed5ec3c2` |
| qualify-thread.py | `e165af4b3c4538d9793d3990c48b5ffa2dc7981eb0d9289deffcae8056092c35` |
| qualify-ordinary-input.py | `10bbfc9fd4afb84df3da1213b0c42eccd32967d1c25ef242d84e186f24409be9` |
| test_ordinary_input.py | `cf22a124cc8b8301a2137ad45970ac86c437ea28167052e68913c7db4507d990` |
| natural_language.rs | `547240be745b4603f9448a2c4895f02d63b25f5f717cb71ff947488f4e52bb63` |
