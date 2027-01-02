"""Install an advisory-only overlay for a qualified project-local Qwen service."""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import runpy
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
MODEL = "qwen3-1.7b-ordinary-candidate-v1"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_private(path, data, check=None):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
            if check:
                check()
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)
    fd = os.open(path.parent, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def profile(mapping, source, model, now):
    scope = mapping["canonical_scope"]
    revision = mapping["revision"]
    expires = now + 30 * 86400
    def pin(name, contract, value):
        return dict(id=name, scope=scope, contract=contract, contract_version="1.0",
                    revision=revision, digest=digest(value))

    host = pin("admission", "cg.admission", source)
    empty = pin("ordinary-input", "cg.prompt", b"")
    output = pin("ArtifactInspection", "cg.output-schema",
                 (ROOT / "schemas/artifact-inspection-output.schema.json").read_bytes())
    aliases, sources, targets = [], [], []
    for resource in mapping["resources"]:
        ref = resource["reference"]
        label = ref["id"]
        if label not in ("plan", "rules", "process", "projection"):
            continue
        provenance, = resource["provenance"]
        if (provenance["reference"] != ref or provenance["freshness"] != "current"
                or provenance["sensitivity"] not in ("NORMAL", "PUBLIC")):
            raise ValueError("Project reference requires review")
        target = dict(ref, scope=scope, digest=ref["digest"].removeprefix("sha256:"))
        targets.append(target)
        sources.append(dict(source=target, tier="RETRIEVED_EVIDENCE", sensitivity_ceiling="NORMAL",
                            trust="CANONICAL_REFERENCE", max_results=1))
        fact = dict(id=label, field="target", tier="RETRIEVED_EVIDENCE",
                    value=dict(kind="TARGET", value=dict(kind="ARTIFACT", reference=target)),
                    source=target, valid_until=expires, relevance="Admitted project resource",
                    span=None, subject=None, protected=False, required_pin=False, supersedes=None,
                    provenance=dict(id=label, source_kind="REPOSITORY", source_id=provenance["source_id"],
                                    source_reference=label, producer=None, acquired_at=None,
                                    source_timestamp=None, parent_provenance=[]),
                    quality=dict(trust="CANONICAL_REFERENCE", sensitivity=provenance["sensitivity"],
                                 confidence=dict(kind="UNKNOWN"), freshness="FRESH",
                                 uncertainty="NONE", conflict="NONE"))
        aliases.append(dict(label=label, kind="ARTIFACT", fact=fact))
    if not aliases:
        raise ValueError("No current project artifacts")
    # Supply the required shape and identity. No approved utterance or
    # exact model exists in this private prompt-only mapping.
    shape = dict(cgsl="1.0", id="ordinary-task", task="INSPECT",
                 target=dict(kind="ARTIFACT", reference=targets[0]),
                 goal=dict(outcome="inspect-artifact", description="Report artifact properties"),
                 output=dict(schema=output), verification=dict(checks=["OUTPUT_SCHEMA_VALID",
                                                                       "NO_UNRESOLVED_REFERENCE"]),
                 state=None, desired_state=None, process=None)
    for key in ("ambiguity", "assumption", "confidence", "constraint", "context", "evidence",
                "history", "input", "knowledge_gap", "observation", "policy", "requires"):
        shape[key] = []
    cgsl = json.dumps(shape, sort_keys=True)
    identity = pin(shape["id"], "cg.task", cgsl.encode())
    binding = dict(scope=scope, request="ordinary", input=empty,
                   conversation=None, task=identity, host_basis=host)
    capture = dict(version="1.0", id="ordinary", revision=revision, binding=binding,
                   captured_at=now, expires_at=expires, basis_refs=[empty, host, identity, output, *targets],
                   permitted_sources=sources, relevant_facts=[], aliases=aliases, temporal_anchors=[])
    return dict(capture=capture, cgsl=cgsl, approval_digest="0" * 64, model=None,
                ordinary_model=dict(port=18093, pin=dict(id=MODEL, version=model["model_version"],
                    artifact_digest=model["artifact_digest"], template_digest=model["template_digest"])))


def check_protocol(hook, binary, args, options, overlay):
    """Require admission of both turn shapes without inference or a credential."""
    document = json.loads(overlay)
    profile = hook["select_mapping"](document, options)["natural_language"]
    prompt = "Inspect rules."
    request = digest(b"ordinary-protocol-probe")
    turn = dict(request=request, input=digest(prompt.encode()))
    profile["ordinary_turn"] = turn
    env = dict(CG_PROMPT_ORDINARY="1", CG_PROMPT_REQUEST=request)
    for fields in ({}, {"turn_id": "probe"}):
        turn.update(fields)
        with tempfile.NamedTemporaryFile(dir=binary.parent) as admission:
            admission.write(json.dumps(document).encode())
            admission.flush()
            launch = list(args)
            launch[launch.index("--admission") + 1] = admission.name
            try:
                result = hook["describe_prompt"](
                    binary, launch, env, options, dict(prompt=prompt, envelope={}),
                    operation="prompt.verify-delivery",
                )
            except hook["PromptWorkerError"] as error:
                raise ValueError(f"cg-prompt protocol check failed ({error.diagnostic})") from None
            except OSError:
                raise ValueError("cg-prompt protocol check failed (launch_error)") from None
            if set(result) != {"verified"} or result["verified"] is not False:
                raise ValueError("cg-prompt protocol check failed (invalid_proof_response)")


def install(*, all_ordinary=False, conversation_focus=False, track_sources=False):
    if not (all_ordinary or conversation_focus):
        raise ValueError("Choose --all-ordinary or --conversation-focus to enable local inference")
    hook = runpy.run_path(str(ROOT / "scripts/codex_gateway_hook.py"))
    _, args, options = hook["launcher"]()
    base = Path(options["--admission"])
    directory = base.parent / "ordinary"
    checks = runpy.run_path(str(Path(__file__).with_name("profile_renewal.py")))
    with checks["locked"](directory):
        _install(hook, args, options, directory, base, checks, conversation_focus, track_sources)


def _install(hook, args, options, directory, base, checks, conversation_focus, track_sources):
    enabled = directory / "enabled.json"
    if enabled.is_symlink():
        raise ValueError("Invalid activation marker")
    if enabled.exists():
        if not enabled.is_file() or enabled.stat().st_size >= 1048576:
            raise ValueError("Invalid activation marker")
        if not track_sources and "source_evidence" in json.loads(enabled.read_bytes()):
            raise ValueError("Disable the tracked profile before changing enrollment")
    for path in (base, directory, directory / "token", directory / "cg-prompt",
                 directory / "state/registry.json"):
        if path.resolve() != path or path.stat().st_uid != os.getuid() or path.stat().st_mode & 0o077:
            raise ValueError("Expected private local installation")
    registry = json.loads((directory / "state/registry.json").read_bytes())
    checks["model_pin"](registry, MODEL)
    model = registry["profiles"][MODEL]["profile"]
    source = base.read_bytes()
    doc = json.loads(source)
    mapping = hook["select_mapping"](doc, options)
    if "natural_language" in mapping:
        raise ValueError("Use the existing natural_language mapping directly")
    if track_sources:
        pin = checks["evidence"](ROOT, mapping)
    mapping["natural_language"] = profile(mapping, source, model, int(time.time()))
    overlay = json.dumps(doc).encode()
    check_protocol(hook, directory / "cg-prompt", args, options, overlay)
    marker = dict(launch=options, admission_sha256=digest(source), overlay_sha256=digest(overlay))
    marker["prompt_scope"] = "all-ordinary"
    if conversation_focus:
        marker["conversation_focus"] = os.urandom(16).hex()
    if track_sources:
        checks["validate"](ROOT, directory, mapping, mapping["natural_language"], pin)
        if base.read_bytes() != source:
            raise ValueError("Admission changed during validation")
        identity = os.urandom(16).hex()
        marker.update(source_evidence=pin, enrollment=identity)
        write_private(hook["ordinary_overlay"](directory, marker), overlay)
        write_private(directory / ("active-" + identity + ".json"), json.dumps(marker).encode())

        def confirm():
            checks["validate"](ROOT, directory, mapping, mapping["natural_language"], pin)
            if (base.read_bytes() != source or hook["launcher"]()[2] != options
                    or hook["ordinary_overlay"](directory, marker).read_bytes() != overlay
                    or json.loads((directory / ("active-" + identity + ".json")).read_bytes()) != marker):
                raise ValueError("Admission changed during staging")

        anchor = dict(source_evidence=pin, enrollment=identity)
        write_private(enabled, json.dumps(anchor).encode(), confirm)
    else:
        write_private(directory / "admission.json", overlay)
        write_private(enabled, json.dumps(marker).encode())


def check_ready():
    connection = http.client.HTTPConnection("127.0.0.1", 18093, timeout=3)
    try:
        connection.request("GET", "/ready")
        response = connection.getresponse()
        if response.status != 200 or json.loads(response.read(1024)) != {"status": "ready"}:
            raise ValueError("model_unavailable")
    except (OSError, ValueError, http.client.HTTPException):
        raise ValueError("model_unavailable") from None
    finally:
        connection.close()


def renew(hook, args, options, now):
    """Called under the project lock. Never create or modify enrollment."""
    base = Path(options["--admission"])
    directory = base.parent / "ordinary"

    def read():
        snapshot = {}
        selected = hook["installed_ordinary"](options, "", snapshot=snapshot, maintenance=True)
        if selected != directory or "enrollment" not in snapshot.get("marker", {}):
            raise ValueError("invalid_binding")
        return snapshot

    if not (directory / "enabled.json").is_file():
        return "disabled"
    if "enrollment" not in hook["ordinary_marker"](directory):
        return "untracked"
    snapshot = read()
    marker = snapshot["marker"]
    document = json.loads(snapshot["overlay"])
    mapping = hook["select_mapping"](document, options)
    previous = mapping.pop("natural_language")
    capture = previous["capture"]
    checks = runpy.run_path(str(Path(__file__).with_name("profile_renewal.py")))
    if not checks["renewal_due"](capture["expires_at"], now):
        return "current"
    source = base.read_bytes()
    model = json.loads((directory / "state/registry.json").read_bytes())["profiles"][MODEL]["profile"]
    if (marker["admission_sha256"] != digest(source)
            or previous != profile(mapping, source, model, capture["captured_at"])):
        raise ValueError("confirmation_required")
    check_ready()
    mapping["natural_language"] = profile(mapping, source, model, now)
    overlay = json.dumps(document).encode()
    check_protocol(hook, directory / "cg-prompt", args, options, overlay)
    candidate = dict(marker, overlay_sha256=digest(overlay))
    staged = hook["ordinary_overlay"](directory, candidate)
    active = directory / ("active-" + marker["enrollment"] + ".json")

    def confirm():
        if (staged.read_bytes() != overlay or hook["launcher"]()[1:] != (args, options)
                or read() != snapshot):
            raise ValueError("confirmation_required")

    write_private(staged, overlay)
    write_private(active.with_suffix(".previous"), json.dumps(marker).encode())
    write_private(active, json.dumps(candidate).encode(), confirm)
    return "renewed"


RETRY = (60, 300, 900)
ACTIONS = {
    "model_unavailable": "Check the loopback service on port 18093.",
    "publication_failed": "Check private storage and the cg-prompt protocol.",
    "source_unavailable": "Restore both admitted source files and their permissions.",
    "confirmation_required": "Review admission, source changes and the qualified registry before reinstalling.",
}


def evaluate(hook, args, options, now, report):
    """Run under locked(). Return the next absolute wake-up time."""
    directory = Path(options["--admission"]).parent / "ordinary"
    anchor = directory / "enabled.json"
    if not anchor.is_file():
        return now + 3600
    state = directory / "maintenance.json"
    if (state.is_symlink() or anchor.is_symlink() or anchor.stat().st_size >= 1048576
            or (state.exists() and (not state.is_file() or state.stat().st_size >= 4096))):
        raise ValueError("invalid_storage")
    identity = digest(anchor.read_bytes())
    incident = json.loads(state.read_bytes()) if state.exists() else {}
    if incident.get("identity") != identity:
        incident = {}
    if incident and now < incident["next"]:
        return incident["next"]
    if incident and incident["attempts"] < len(RETRY):
        # Consume the slot before execution to avoid replay following a crash.
        incident["attempts"] += 1
        incident["next"] = deadline(incident, now)
        write_private(state, json.dumps(incident).encode())
    try:
        status = renew(hook, args, options, now)
    except OSError:
        reason = "publication_failed"
    except hook["OPTIONAL_ERRORS"] as error:
        reason = str(error)
        if reason.startswith("cg-prompt protocol check failed"):
            reason = "publication_failed"
        if reason not in ACTIONS:
            reason = "confirmation_required"
    else:
        if status in ("current", "renewed"):
            state.unlink(missing_ok=True)
        return now + 3600
    if not incident:
        incident = dict(identity=identity, first=now, attempts=0, warned=[])
    # Older state records only the last warning. Keep its original retry clock.
    if "warned" not in incident:
        incident["warned"] = [incident["reason"]]
    warn = reason not in incident["warned"]
    if warn:
        incident["warned"].append(reason)
    incident["reason"] = reason
    if reason not in ("publication_failed", "model_unavailable"):
        incident["attempts"] = len(RETRY)
    incident["next"] = deadline(incident, now)
    write_private(state, json.dumps(incident).encode())
    if warn:
        try:
            available = hook["installed_ordinary"](options, "") == directory
        except hook["OPTIONAL_ERRORS"]:
            available = False
        delivery = "valid capture retained" if available else "canonical delivery withheld"
        project = json.dumps(options["--project"][:80])
        report(f"CG project {project} ordinary {reason}, {delivery}. {ACTIONS[reason]}")
    return incident["next"]


def deadline(incident, now):
    for i, offset in enumerate(RETRY):
        if i >= incident["attempts"] and incident["first"] + offset > now:
            incident["attempts"] = i
            return incident["first"] + offset
    incident["attempts"] = len(RETRY)
    return now + 3600


def maintain():
    hook = runpy.run_path(str(ROOT / "scripts/codex_gateway_hook.py"))
    checks = runpy.run_path(str(Path(__file__).with_name("profile_renewal.py")))
    while True:
        now = int(time.time())
        try:
            _, args, options = hook["launcher"]()
            directory = Path(options["--admission"]).parent / "ordinary"
            with checks["locked"](directory):
                wake = evaluate(hook, args, options, now, lambda msg: print(msg, flush=True))
        except BlockingIOError:
            wake = now + 60
        except hook["OPTIONAL_ERRORS"]:
            print("CG ordinary maintenance unavailable. Check launcher and private storage.", flush=True)
            wake = now + 3600
        time.sleep(max(1, wake - time.time()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--all-ordinary", action="store_true",
                        help="Send eligible ordinary prompts to local Qwen even without a project name")
    parser.add_argument("--conversation-focus", action="store_true",
                        help="Enable all ordinary prompts and one-turn private artifact focus")
    parser.add_argument("--track-sources", action="store_true",
                        help="Require the admitted rules and process files to stay current")
    parser.add_argument("--maintain", action="store_true",
                        help="Check previously tracked enrollment at startup and hourly")
    args = parser.parse_args()
    if vars(args).pop("maintain"):
        if any(vars(args).values()):
            parser.error("--maintain cannot install profiles")
        maintain()
        raise SystemExit
    if not (args.all_ordinary or args.conversation_focus):
        parser.error("choose --all-ordinary or --conversation-focus to enable local inference")
    install(**vars(args))
