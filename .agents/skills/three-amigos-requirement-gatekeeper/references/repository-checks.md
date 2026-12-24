# Cognitive Gateway review inputs

Resolve these paths from the target checkout root. Inspect their current content;
this map is navigation, not a frozen claim about delivery or operating mode.

For ordinary development follow the [project lifecycle](../../../../docs/engineering/project-lifecycle.md)
and its [verification and delivery rules](../../../../docs/engineering/project-lifecycle.md#verification-and-delivery).
Explicit inspections end at the current-turn hook boundary.

## Authority and scope

- `.agents/AGENTS.md`: operating mode and agent governance. Apply the hardening
  workflow only when its mode and requested scope call for it.
- `docs/adr/`, especially ADR-008/009/020/021 for inbound and shared sessions;
  `docs/shared-session-contract.md`: ownership, trusted authority and v1/v2 limits.
- The complete named issue and parent, including later additions, and
  `tests/scripts/epic04-acceptance.json` for the EPIC-04 criteria, production
  owners and required evidence levels. For historical acceptance and gap
  planning, inspect `docs/epic-04-acceptance.md` and `docs/epic-04-gap-plan.md`
  at Git revision `59f6db7e29478e2903cf69d6e5c7e65632876710`.

## Delivered path

Follow the `cg-mcp` target declared in `crates/gateway-daemon/Cargo.toml` to
`crates/gateway-daemon/src/bin/cg-mcp.rs`. Trace the relevant branch through
admission in `codex_workspace.rs`, `local_mcp/`, and the implementations in
`codex_canonical.rs` or `local_sessions.rs` to
`crates/gateway-application/src/codex/` and the shared session services. Inspect
the actual constructors, admission and concrete persistence wiring. Follow
installation/configuration in `crates/gateway-daemon/src/codex_setup.rs` (`cg-local --setup`) and operator
docs; an injected host is a separate path.

Confirm ownership and durability from `docs/shared-session-implementation.md`,
the application code and daemon storage/migrations. For a different slice,
trace its own launcher and effect boundary instead of requiring session work.

## Commands and evidence

`tests/scripts/quality-gates.json` and `.github/workflows/rust.yml` define the current
Rust/Python checks. Resolve the commands applicable to the slice and record
which were actually executed. A documentation/skill change does not require
rerunning unrelated production qualification to claim that bounded change.

- Skill package: run the available skill-creator `scripts/quick_validate.py`
  against `.agents/skills/three-amigos-requirement-gatekeeper`; also resolve its
  relative reference links. The validator establishes structure, not behavior.
- Architecture/evidence regression: `python3 -m unittest discover -s tests/architecture -p 'test_*.py'`
  and `bash tests/scripts/check-architecture.sh`.
- Component evidence: `tests/scripts/qualify-codex-local.py` and
  `docs/codex-release-qualification.md`.
- Shared-service/database evidence: `tests/scripts/qualify-shared-sessions.sh`.
  The historical `docs/evidence/EPIC-04.13-shared-runtime.json` is available at
  the Git revision above.
- Installed-client evidence: `tests/scripts/qualify-installed-codex.py` and
  `docs/codex-installed-client-qualification.md`. Inspect substitutions,
  initialize identity, client/binary identity, source binding and actual calls.
- Full-parent acceptance: `python3 tests/scripts/qualify-epic04.py --run --output target/epic04-acceptance`.
  Inspect the runner's prerequisites before executing; missing database/client/
  toolchain evidence is NOT_RUN/BLOCKED. A reconciliation without those reports
  must reject closure.

Reports in local qualification output, Git history or CI artifacts may describe
earlier revisions. Compare source/artifact bindings and limitations before using
them for current acceptance.
Do not change a report status or reduce parent criteria to obtain a green gate.
Use these inputs in the [Three Amigos workflow](../SKILL.md) and attach the
specific sources and observed command results to the claim ledger.

For this skill's origin read [source.md](source.md). The
[historical validation](../../../../docs/three-amigos-skill-validation.md) records
role passes for the earlier workflow. Its scenario walkthroughs provide
historical case evidence for the earlier adaptation.
