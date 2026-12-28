# Resume a development checkpoint

The [#580](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/issues/580)
operator pilot uses the [shared session owner](shared-session-contract.md)
and the existing PostgreSQL journal. A handoff carries references for
the developer. It never advances the session or copies consent.

Use the [local operator](session-operations.md) with an admitted, clean
Git checkout under exclusive writer control. Both clients must establish
the same principal, workspace, project, binding and client owner. The
client owner is the mapped session identity, separate from the task
session in the request. A new identity cannot take ownership.

## Private launcher input

In the matching private admission add this illustrative object under
`sessions.handoff`. The operator must independently verify each referenced
step, decision, question and next action against the current work record
and [development receipts](engineering/development-verification.md).
Use only authorized identifiers. Never copy a prompt, secret or approval.
Refresh the evidence revision after every material change.

```json
{
  "action": "checkpoint-development",
  "session": "task-session",
  "task": "github-1342793819-580",
  "git": "/usr/bin/git",
  "head": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "evidence_revision": "evidence-1",
  "revision": 1,
  "generation": 0,
  "notes": {
    "verified": ["check-42"],
    "decisions": ["decision-1"],
    "questions": ["question-1"],
    "next": "review-1"
  }
}
```

Use the actual HEAD and current session revision. Limit the three lists
to 32 references combined. Start generation at zero for a fresh task.
Call `cg-local --operation session.authority` with the usual admission,
scope and caller options and a private request file containing
`{"session_id":"task-session","issuer":"operator","decision":"checkpoint-development"}`.
The issuer must be the current admitted principal. For each later request
update the private plan and matching decision together.

- **Checkpoint** stores notes for the current live session fence and
  returns the next generation. This does not suspend running workers.
- **Resume** uses `resume-development` and that generation. Reauthorize
  the notes, refresh HEAD and provide the current evidence and session
  revisions first. Only one caller can consume a generation. Changed
  assumptions yield `reconcile` flags without returning the notes.
- **Forget** uses `forget-development` with the current generation to
  clear notes and advance the counter. Never replay a previous summary
  after deletion. This operation does not erase the session journal.

Keep the original session and checkout available until the handoff is
reconciled. Resolve outstanding dispatches through normal session recovery.
On a lost response check the durable generation with the store operator
before further action. A stale generation cannot authorize another resume.
No operation in this pilot replays a mutation or promotes a verification.

## Focused proof

Build `cargo build --locked -p gateway-daemon --bin cg-local` on Linux.
Run `python3 -B tests/scripts/cognitive-test-host.py cargo test --locked -p gateway-daemon --lib postgres_handoff`.
The disposable CLI test exercises both client labels with an identical
owner, a reconnect, competing requests and an unresolved dispatch.
Installed handoff and independent operator review remain separate evidence.
