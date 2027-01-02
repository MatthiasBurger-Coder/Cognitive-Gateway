"""Install explicitly scoped read-only profiles for the project's Codex hook."""

import fcntl
import hashlib
import json
import os
import re
from pathlib import Path
import tempfile

import codex_gateway_hook as hook

ROOT = hook.ROOT
STEP = "step-condition.0"
PROCESS = dict(
    id="catalog-inspection",
    version=1,
    digest="8573c8c3d58140474de758d21e40b3ab46c1286f16fd89993093eca5804e7c83",
)


def catalog_snapshot():
    """Disambiguate shared skill providers in a private, versioned runtime view."""
    owners = {r.skill: r.agent for r in hook.ROUTES.values()}
    files = {}
    for folder, pattern in (
        ("skills", "*.json"),
        ("agents", "*.json"),
        ("processes", "*.feature"),
    ):
        for path in sorted((ROOT / "catalog" / folder).rglob(pattern)):
            hook.require(path.resolve() == path, "Unexpected catalog link")
            content = path.read_bytes()
            if folder == "agents":
                agent = json.loads(content)
                agent["skill_ids"] = sorted(
                    (set(agent["skill_ids"]) - owners.keys())
                    | {s for s, a in owners.items() if a == agent["id"]}
                )
                content = json.dumps(agent, sort_keys=True).encode()
            files[path.relative_to(ROOT / "catalog")] = content
    files[Path("processes/catalog-inspection.feature")] = (
        ROOT / "operations/codex/catalog-inspection.feature"
    ).read_bytes()
    digest = hashlib.sha256()
    for path, content in files.items():
        digest.update(str(path).encode() + b"\0" + hashlib.sha256(content).digest())
    parent = ROOT / ".codex/inspection-catalogs"
    parent.mkdir(exist_ok=True)
    target = parent / digest.hexdigest()
    if not target.exists():
        with tempfile.TemporaryDirectory(dir=parent) as tmp:
            for path, content in files.items():
                dest = Path(tmp) / path
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(content)
            Path(tmp).rename(target)
    hook.require(
        {
            p.relative_to(target): p.read_bytes()
            for p in target.rglob("*")
            if p.is_file()
        }
        == files,
        "Unexpected runtime catalog drift",
    )
    return target


def build(base, route, catalog, cg, *, desktop_client=None):
    cap = route.capability
    skill = json.loads((catalog / "skills" / (route.skill + ".json")).read_text())
    (capability,) = skill["provided_capabilities"]
    inputs = set(route.fields)
    if route.prerequisite in ("repository.available", "quality-gate.available"):
        inputs.add("repository.snapshot")
    hook.require(
        capability["id"] == cap
        and capability["class"] == "INSPECT"
        and capability["constraints"] == ["read-only"]
        and set(capability["input_kinds"]) == inputs
        and capability["preconditions"] == [route.prerequisite],
        "Incompatible capability",
    )
    mapping = {
        k: base[k]
        for k in (
            "scope",
            "canonical_scope",
            "session_id",
            "principal",
            "revision",
            "repository",
        )
    }
    mapping["resources"] = []

    def register(name, contract, document):
        encoded = json.dumps(
            document, sort_keys=True, separators=(",", ":"), ensure_ascii=False
        ).encode()
        ref = dict(
            id=name,
            contract=contract,
            contract_version="1.0",
            revision="1",
            digest="sha256:" + hashlib.sha256(encoded).hexdigest(),
        )
        mapping["resources"].append(
            dict(
                schema_version="1.0",
                scope=mapping["scope"],
                reference=ref,
                document=document,
                provenance=[
                    dict(
                        reference=ref,
                        source_id=name,
                        source_revision="1",
                        freshness="current",
                        sensitivity="NORMAL",
                        lineage=[],
                    )
                ],
            )
        )
        return ref

    rules = dict(
        schema_version=1,
        planning=dict(observation=cap),
        resolution=dict(
            required_process=PROCESS,
            semantics={route.prerequisite: "ALWAYS"},
            primary_agents={STEP: route.agent},
            activities={STEP: cap.split(".")[1]},
            priorities=[dict(provider=dict(skill=route.skill), priority=10)],
        ),
    )
    process = dict(
        schema_version=1,
        expected_revision=0,
        instance=dict(
            id="codex-inspection",
            definition_id=PROCESS["id"],
            definition_digest=PROCESS["digest"],
            definition_version=1,
            current_state="START",
            previous_state=None,
            revision=0,
            status="RUNNING",
            active_gates={},
            blockers={},
            context_references=[],
            evidence=[],
            history=[],
            retry_attempts={},
            waiting_condition=None,
        ),
    )
    execution = dict(operating_mode="DEVELOPMENT", execution_profile="FULL_PATH")
    context = dict(
        execution,
        schema_version=1,
        scope=mapping["canonical_scope"],
        context=dict(id="workspace", schema_version="1.0"),
        observed_state_id="current",
        situation_id="inspection",
        records=dict(facts=[], observations=[], provenances=[], evidence=[]),
        unknown_subjects=[cap],
    )
    intent = dict(
        schema_version="1.0",
        id="inspection",
        original_input=None,
        desired_state=dict(
            schema_version="1.0",
            id="inspection-goal",
            acceptance_criteria=[],
            constraints=[],
            conditions=[
                dict(
                    id="inspected",
                    subject=cap,
                    operator="EQUALS",
                    expected=dict(kind="BOOLEAN", value=True),
                )
            ],
            expression=dict(kind="CONDITION", value="inspected"),
        ),
    )
    assessment = hook.run([cg, "assess", "--context", "-", "--json"], context)
    shared = ["--catalog", catalog, "--rules", json.dumps(rules), "--json"]
    plan = hook.run(
        [cg, "plan", "--context", "-", "--intent", json.dumps(intent), *shared],
        assessment,
    )
    basis = hook.run(
        [cg, "resolve", "--plan", "-", "--process", json.dumps(process), *shared], plan
    )["resolution"]["basis"]
    policy = dict(
        execution,
        schema_version=1,
        basis=basis,
        policies=[
            dict(
                id="inspect-policy",
                description="Read-only desktop inspection" if desktop_client else "Read-only Codex inspection",
                allowed_capabilities=[cap],
            )
        ],
        steps={
            STEP: dict(
                authorizations={cap: "GRANTED"},
                evidence=[route.prerequisite],
                prerequisites_satisfied=True,
                satisfied_constraints=["read-only"],
            )
        },
    )
    projection = dict(
        schema_version=1,
        basis=basis,
        process=PROCESS,
        step=STEP,
        id="compiled-context",
        decision_reference="codex-inspection",
        state_decision="initial-state",
        target_runtime=desktop_client or "codex",
        state=dict(
            blocker_state="CLEAR", gate_state="PENDING", workflow_state="RUNNING"
        ),
        task=dict(id="inspect-task", intent=capability["description"]),
        workflow="inspect-workflow",
        workflows=[
            dict(
                id="inspect-workflow",
                description="Read-only inspection",
                policy_id="inspect-policy",
                primary_agent_id=route.agent,
                skill_ids=[route.skill],
            )
        ],
    )
    mapping["canonical"] = dict(
        catalog=str(catalog),
        plan=register("plan", "cg.plan", plan),
        rules=register("rules", "cg.composition-rules", rules),
        process=register("process", "cg.process-snapshot", process),
        policy=policy,
    )
    register("projection", "cg.context-projection", projection)
    if desktop_client:
        # The local host accepts assessment input only from an admitted source.
        register("assembly", "cg.situation-assembly", context)
    return dict(schema_version=1, mappings=[mapping])


def previous_set(pointer):
    """Detect opt-out or individual capability revocation while staging."""
    if not pointer.exists():
        hook.require(not pointer.is_symlink(), "Invalid inspection pointer")
        return None
    hook.private_inspection(pointer)
    raw = pointer.read_bytes()
    marker = json.loads(raw)
    hook.require(re.fullmatch("[a-f0-9]{64}", marker["revision"])
                 and re.fullmatch("[a-f0-9]{32}", marker["generation"]),
                 "Invalid inspection pointer")
    folder = pointer.parent / marker["revision"] / marker["generation"]
    hook.require(folder.resolve().is_relative_to(pointer.parent)
                 and folder.resolve() == folder, "Invalid profile directory")
    return raw, {p.name: hashlib.sha256(p.read_bytes()).digest()
                 for p in folder.glob("*.json") if not p.is_symlink()}


def install(cg, options, dest):
    pointer = hook.inspection_pointer(dest)
    before = previous_set(pointer)
    binding = hook.inspection_binding(options)
    base = hook.select_mapping(
        json.loads(Path(options["--admission"]).read_text()), options
    )
    catalog = catalog_snapshot()
    generation = os.urandom(16).hex()
    hashes = {}
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        for name, route in hook.ROUTES.items():
            path = Path(tmp) / (route.capability + ".json")
            profile = build(base, route, catalog, cg)
            with path.open("x") as f:
                path.chmod(0o600)
                json.dump(profile, f)
                f.flush()
                os.fsync(f.fileno())
            hashes[path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
            hook.authorize(name, route, path)
        Path(tmp).rename(dest / generation)
    marker = dict(revision=dest.name, binding=binding, generation=generation, files=hashes)
    with tempfile.NamedTemporaryFile(dir=pointer.parent, delete=False) as staged:
        try:
            staged.write(json.dumps(marker).encode())
            staged.flush()
            os.fsync(staged.fileno())
            for filename, expected in hashes.items():
                path = dest / generation / filename
                hook.private_inspection(path)
                hook.require(hashlib.sha256(path.read_bytes()).hexdigest() == expected,
                             "Staged inspection profile changed")
            hook.require(hook.launcher()[::2] == (cg, options) and hook.profile_root(options) == dest
                         and hook.inspection_binding(options) == binding
                         and catalog_snapshot() == catalog and previous_set(pointer) == before,
                         "Changed inspection inputs. Review again.")
            os.replace(staged.name, pointer)
        finally:
            Path(staged.name).unlink(missing_ok=True)


def main():
    cg, _, options = hook.launcher()
    dest = hook.profile_root(options)
    dest.parent.mkdir(mode=0o700, exist_ok=True)
    info = dest.parent.stat()
    hook.require(dest.parent.resolve() == dest.parent and info.st_uid == os.getuid()
                 and not info.st_mode & 0o022, "Invalid inspection root")
    fd = os.open(dest.parent, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_NB | fcntl.LOCK_EX)
        dest.mkdir(mode=0o700, exist_ok=True)
        hook.private_inspection(dest, folder=True)
        install(cg, options, dest)
    finally:
        os.close(fd)


if __name__ == "__main__":
    main()
