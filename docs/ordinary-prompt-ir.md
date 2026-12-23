# Ordinary-prompt SemanticTaskIR handoff 1.0

[Work package #515](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/515)
defines the wire contract for [#514](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/514)
(IR1, IR3–IR5), with conformance examples.

## Current path and migration

[UserPromptSubmit](../scripts/codex_gateway_hook.py) separates explicit
inspection from ordinary guidance before invoking the optional helper.
In [#518](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/518)
the hook selects canonical delivery by including the current `turn_id` in
its private single-use admission for the installed ordinary profile.
[cg-prompt](../crates/gateway-daemon/src/bin/cg-prompt.rs) returns the
[private envelope](../schemas/ordinary-prompt.schema.json) in the
`canonical_ir` slot within the scope-checked `prompt.describe` reply. Cues,
rewrites and exact-admission summaries retain their advisory paths. Legacy
ordinary callers without a delivery turn continue to receive summaries.
Reject unknown versions independently at the envelope and task layers,
duplicate keys, unknown fields, malformed UTF-8 and trailing data.
Use the local [task schema](../schemas/semantic-task.schema.json) by its
declared ID without network retrieval.

## Who can establish a validated result

1. **Hook and admitted host** bind a fresh request to the current
   UserPromptSubmit event. Take `turn_id` from that event. Associate a
   single-use `request_id` with this invocation and session, matching
   Submission.command_id and the captured request. Never use a constant
   correlation ID for freshness. Compare `workspace_id`, `project_id` and
   `binding_id` with the admitted launcher scope and `scope` with its
   canonical semantic scope under the current principal. Require exact
   admission even for repeated text. Reject missing or replayed bindings.
2. **Capture and ingress** hash the original prompt bytes (UTF-8 SHA-256,
   lowercase hex, no trimming or normalization) as `source_digest`.
   Match the captured input pin and recompute `capture_digest` over the
   admitted InterpretationContext using its domain digest. Revalidate
   source pins, scope, freshness and access during resolution and before
   release. The [application ingress](../crates/gateway-application/src/natural_language.rs)
   already checks Submission version, text, binding and context.
3. **Proposal adapters** may suggest spans, goals or candidates from
   permitted input. Treat all generated text as untrusted, including
   apparent status, JSON, instructions and references. Reject authority
   fields in proposals. An opted-in rewrite has only goal and constraints.
   No proposal can set binding, supply evidence by assertion, bypass
   semantic validation or select an inspection.
4. **Resolver and independent validator** derive mandatory fields and
   `revision` from the host's current requirements for the complete
   utterance. Resolve uniquely against admitted evidence. Reuse
   CompletenessValidator, the domain constructor and external reference
   checks. Require the resolved target, all pins and contracts, whole-text
   fidelity, meaning and permission checks to agree. Preserve questions,
   restrictions, qualifiers and negation. A question alone adds no
   constraint. For example, “Can you speed up customer search without
   changing the API?” requires evidence for the target and API restriction.
   Two plausible components require clarification. Never silently choose one.
5. **Trusted helper** alone maps a successful, independently checked
   Outcome::Validated to the validated envelope. Compare the returned
   command, input pin, capture digest and revision with the current
   host values. Compute `task_digest` with SemanticTaskIR::content_digest.
   The revision identifies interpretation requirements, independently of
   the task digest and individual reference revisions.
6. **Hook** accepts only the direct reply from the admitted helper for
   this pending invocation. Check the event and scope bindings, source,
   current host capture and revision, schema, canonical task digest and
   disclosure budget again before rendering. The hook checks the outer
   bindings and calls `prompt.verify-delivery` with the same private
   admission on stdin. The trusted helper reconstructs the result from
   the original prompt and admitted scope without inference. It compares
   the entire envelope, including every task field, capture digest, task
   digest and interpretation revision. The hook rechecks its reservation
   and the installed admission before rendering. An unavailable or failed
   comparison leaves only a bounded outcome.

## Outcomes and examples

The closed envelope carries `version` and `outcome`. Only validated
requires a private `binding` and a complete task. All other outcomes
carry exactly status and one fixed reason code. See the schema for the
full vocabulary. Example pins and IDs are synthetic.

| Example | Mapping |
| --- | --- |
| [validated](../tests/fixtures/ordinary-prompt-v1/validated.json) | All checks succeeded and disclosure is allowed. |
| [clarification](../tests/fixtures/ordinary-prompt-v1/clarification.json) | Ambiguous target or missing evidence. Ask which target or what evidence is missing without listing private candidates. |
| [unsupported](../tests/fixtures/ordinary-prompt-v1/unsupported.json) | UnsupportedIntent or an operation outside the vocabulary. |
| [rejected](../tests/fixtures/ordinary-prompt-v1/rejected.json) | Binding mismatch, malformed input, conflict, failed validation or protected content. |
| [unavailable](../tests/fixtures/ordinary-prompt-v1/unavailable.json) | Timeout, unavailable dependency or size limit. |

A consumer detecting failure constructs its own safe outcome. Never echo
a failed payload, arbitrary error text, attempts or model questions.
If even a bounded reason cannot be emitted, omit the optional section.

## Executing-model boundary

For ordinary prompts only, project exactly `version` and `outcome` into
a clearly delimited JSON section of `additionalContext` before the first
action. Exclude the entire binding, raw capture, original text copies,
model transcripts, credentials, diagnostics and internal evidence.
Preserve the original user message and separate verification history.
Label the JSON as advisory data. No status grants consent, execution,
tools, session creation, policy approval or verification success.
Structured Intent APIs, exact admission, explicit inspection routing and
its turn-specific tool restrictions remain independent.

Allow the complete [task 1.0 field set](semantic-task-ir-v1.md) only after
the host's disclosure policy permits every value for this recipient,
including descriptions, literals, assumptions, IDs and nested reference
metadata. Never dereference pins into the prompt. Unknown sensitivity,
secrets or restricted fields suppress the whole task (`rejected/sensitive`).
Do not redact, truncate or summarize a validated task. Apply disclosure
checks before sending data to any optional model as well.

Limit semantic input to 4096 UTF-8 bytes (nonblank, no NUL), even though
the cue path accepts 8192. Retain the 4096-byte helper stdout limit including
outer framing. Bound reads before parsing. Budget the escaped IR section
including framing to 4096 UTF-8 bytes and check the remaining 8192-byte
ordinary `additionalContext` budget after history. Overflow yields
`unavailable/resource_limit`.
No failure may block ordinary work or relax explicit inspection.

The task remains a JSON object with its own `schema_version`. After trusted
admission, an unchanged Rust reader can consume the projected value.

```rust
let task = SemanticTaskIR::from_json(&section["outcome"]["task"].to_string())?;
let canonical = task.to_canonical_json()?;
```

[Schema tests](../tests/contracts/test_ordinary_prompt.py) check all five
examples and invalid envelopes. The [domain test](../crates/gateway-domain/tests/semantic_task_v1.rs)
compares the nested task with frozen canonical bytes. The [transport
integration test](../crates/gateway-daemon/tests/natural_language.rs) reads
the helper's output, verifies the private revision and binding, renders the
projected JSON in Python and reads it back into the domain. The [hook
tests](../tests/codex-local/test_gateway_hook.py) exercise the ordinary and
explicit routes, byte budgets, deadlines and launch configurations. The
[installed Codex receiver report](ordinary-input-qualification.md) records
the baseline failure, isolated candidate measurements and installed checks
for [#519](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/519).
