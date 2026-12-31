"""Isolated Linux Pi/Codex adapter. Never register as the sole mandatory guard."""
import fcntl
import json
import os
from pathlib import Path
import re
import runpy
import select
import signal
import subprocess
import sys
import time
from contextlib import contextmanager

START = time.monotonic()
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from edit_notice import notify
from regression_warning import claim
from local_admission import read_admission, write_candidate
from project_snapshot import Unavailable, canonical, clean_head, digest, git, projected_facts, reconcile, scope_key

TRIGGER = runpy.run_path(str(HERE / "codex_gateway_hook.py"))["TRIGGER"]
situation = runpy.run_path(str(HERE / "publish-local-project-facts.py"))["situation"]


class Stop(Exception):
    pass


def require(condition, reason="invalid"):
    if not condition:
        raise Stop(reason)


@contextmanager
def worker(command, root):
    with subprocess.Popen(command, cwd=root, env={}, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL) as child:
        try:
            yield child
        finally:
            if child.poll() is None:
                child.kill()


def send(child, obj):
    child.stdin.write(canonical(obj) + b"\n")
    child.stdin.flush()


def line(child):
    data = child.stdout.readline(1048577)
    require(data.endswith(b"\n") and len(data) <= 1048576, "dispatch_failed")
    return data


def launch(profile, mapping, root, binary):
    scope = mapping["scope"]
    return [binary, "--client-name", profile["client"], "--client-version", profile["version"],
           "--principal", mapping["principal"], "--session", mapping["session_id"],
           "--workspace", scope["workspace_id"], "--project", scope["project_id"],
           "--binding", scope["binding_id"], "--admission", profile["admission"],
           "--cwd", str(root), "--repository", str(root)]


def recall(profile, mapping, root):
    """Reopen the admitted source on every use, even on a #479 receipt hit."""
    pin = profile.get("recall")
    if pin is None:
        return None
    require(type(pin["repository"]) is int and pin["repository"] > 0
            and re.fullmatch(r"#[1-9][0-9]*", profile["issue"])
            and re.fullmatch(r"[a-f0-9]{64}", pin["policy"]))
    cmd = launch(profile, mapping, root, str(Path(profile["mcp"]).with_name("cg-local")))
    cmd.extend(["--operation", "session.authority", "--request", "/dev/stdin"])
    request = dict(session_id=pin["session"], issuer=mapping["principal"], decision="inspect-experience")
    with worker(cmd, root) as host:
        send(host, request)
        host.stdin.close()
        reply = json.loads(line(host))
        require(host.wait(timeout=0.5) == 0 and reply["status"] == "ok", "denied")
    result = reply["result"]
    lesson = result.get("lesson")
    if lesson is None:
        return None
    target = result["target"]
    require(result["eligible"] is True and not result["conflicts"]
            and target["session"] == pin["session"] and target["revision"] == lesson["revision"]
            and target["scope"] == lesson["scope"] == mapping["canonical_scope"]
            and target["snapshot"] == lesson["evidence"], "stale")
    action = lesson["add_test"]
    source = re.fullmatch(r"github-([1-9][0-9]*)-([1-9][0-9]*)", lesson["source"])
    if (not source or int(source[1]) != pin["repository"] or "#" + source[2] == profile["issue"]
            or lesson["policy"] != pin["policy"] or profile["targets"] != [action["module"]]
            or action["constraints_digest"] != digest(profile["constraints"])):
        return None
    return lesson


def inspect(profile, mapping, root, resource):
    scope = mapping["scope"]
    client = profile["client"]
    version = profile["version"]
    with worker(launch(profile, mapping, root, profile["mcp"]), root) as host:
        def exchange(number, method, params):
            send(host, dict(jsonrpc="2.0", id=number, method=method, params=params))
            response = json.loads(line(host))
            require(response.get("id") == number and response["jsonrpc"] == "2.0")
            require("error" not in response, "denied")
            return response["result"]

        init = exchange(1, "initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                             clientInfo=dict(name=client, version=version)))
        require(init["protocolVersion"] == "2025-11-25")
        send(host, dict(jsonrpc="2.0", method="notifications/initialized"))
        ref = resource["reference"]
        request = dict(schema_version="1.0", scope=scope, operation="situation.inspect",
                       input=dict(situation=dict(kind="reference", reference=ref)),
                       execution=dict(operating_mode="DEVELOPMENT", execution_profile="FULL_PATH"),
                       correlation=dict(request_id=ref["id"]))
        send(host, dict(jsonrpc="2.0", id=2, method="tools/call",
                        params=dict(name="cg_situation_inspect_v1", arguments=request)))
        # Only a missing response after the admitted call was sent is optional.
        if not select.select([host.stdout], [], [], 2)[0]:
            return {"status": "optional_unavailable"}
        reply = json.loads(line(host))
        require(reply["jsonrpc"] == "2.0" and reply["id"] == 2)
        require("error" not in reply and reply["result"]["isError"] is False, "denied")
        result = reply["result"]["structuredContent"]
        require(result["status"] == "ok" and result["scope"] == scope, "denied")
        require(result["provenance"] == resource["provenance"]
                and canonical(result["result"]["canonical_result"]["document"]) == canonical(resource["document"])
                and any(t["id"] == mapping["session_id"] and t["revision"] == mapping["revision"]
                        for t in result["explainability"]), "stale")
        host.stdin.close()
        require(host.wait(timeout=0.5) == 0, "dispatch_failed")
    return {"status": "hit", "evidence": [ref["id"], ref["digest"]]}


def windows_git(root, *args, stdin=None):
    # Keep index, attributes, filter configuration and status on the same host.
    # Never resolve an executable via a checkout directory or a profile string.
    return subprocess.check_output(
        ["/mnt/c/Program Files/Git/cmd/git.exe", "--no-replace-objects",
         "-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL",
         "-c", "core.untrackedCache=false", *args],
        cwd=root, input=stdin, stderr=subprocess.DEVNULL,
        env={"WSLENV": "GIT_NO_LAZY_FETCH", "GIT_NO_LAZY_FETCH": "1"},
    )


def current(root, profile):
    branch = git(root, "rev-parse", "--abbrev-ref", "HEAD").decode().strip()
    try:
        if "windows_git" not in profile:
            return branch, clean_head(root)
        require(profile["windows_git"] is True and re.match(r"^/mnt/[a-z]/", str(root))
                and subprocess.check_output(["/usr/bin/findmnt", "-n", "-o", "FSTYPE", "-T", root]).strip()
                == b"9p", "invalid_windows_git")
        # Reject a different repository, index location or revision across WSL interop.
        top = windows_git(root, "rev-parse", "--show-toplevel").decode().strip()
        require(subprocess.check_output(["/usr/bin/wslpath", "-u", top]).decode().strip() == str(root)
                and (root / ".git").is_dir() and not (root / ".git").is_symlink(), "foreign_workspace")
        head = clean_head(root, git=windows_git)
        require(git(root, "rev-parse", "--verify", "HEAD^{commit}").decode().strip() == head, "stale")
        return branch, head
    except Unavailable as error:
        raise Stop("stale") from error


def project(profile, root, admission, identity):
    mapping, = [m for m in admission["mappings"] if m["repository"] == str(root)
                and m["session_id"] == profile["session"]]
    branch, revision = identity
    scope = scope_key(root, mapping)
    snapshot = reconcile(root, scope, revision, None, allow_tsw=profile.get("kind") == "advisory")
    name = "cg-project-tests"
    subject, value, path, details = projected_facts(snapshot)[name]
    evidence = canonical({"source_digest": snapshot["source_digest"], "facts": details}).decode()
    expected = situation(mapping["scope"], revision, name, subject, value, path, evidence, origin="git:" + scope)
    actual, = [r for r in mapping["resources"] if r["reference"]["id"] == name]
    require(canonical(actual) == canonical(expected), "stale")
    return mapping, expected, details, snapshot["source_digest"]


def evidence(profile, mapping, root, resource, details, lesson=None):
    try:
        result = inspect(profile, mapping, root, resource)
    except Stop as error:
        if str(error) not in ("denied", "invalid", "stale", "dispatch_failed"):
            raise
        return {"status": str(error)}
    except (OSError, subprocess.SubprocessError):
        return {"status": "dispatch_failed"}
    except (ValueError, KeyError, TypeError):
        return {"status": "invalid"}
    if result["status"] != "hit":
        return result
    if lesson:
        result["evidence"].append(
            "Consider adding the verified CI test job to the plan. Same project, module, constraints and policy. "
            "Current repository rules govern. " + canonical(lesson).decode())
    if "test_roots" in details:
        matched = []
        for directory, count in sorted(details["test_roots"].items()):
            module = directory.removesuffix("/tests")
            if any(path in ("pytest.ini", "pyproject.toml") or path.startswith(module + "/")
                   for path in profile["targets"]):
                matched.append(f"{count} tracked test files in {directory}")
        if not matched and not lesson:
            return {"status": "no_match"}
        result["evidence"].extend(matched)
        return result
    members = {member for member in details["affected_members"]
               if any(path.startswith(member + "/") for path in profile["targets"])}
    affected = {m for member in members for m in details["affected_members"][member]}
    tests = [t for t in details["tests"] if t.split("/tests/")[0] in affected or "Cargo.toml" in profile["targets"]]
    if details["manifest_test"] and any(Path(t).name == "Cargo.toml" for t in profile["targets"]):
        tests.append(details["manifest_test"])
    if not tests and not lesson:
        return {"status": "no_match"}
    # Project test roots and counts, regardless of inventory size. No truncated paths.
    roots = sorted({str(Path(t).parent) for t in tests})
    result["evidence"].extend([f"{len(set(tests))} affected test files", *roots])
    if details["manifest_test"] in tests:
        result["evidence"].append(details["manifest_test"])
    return result


def decide(binary, root, request, lookup):
    with worker([binary], root) as child:
        send(child, request)
        answer = line(child)
        if answer == b"lookup\n":
            send(child, lookup())
            answer = line(child)
        require(child.wait(timeout=0.5) == 0, "dispatch_failed")
        return json.loads(answer)


def policy(profile, flag, **facts):
    """Local Rust decision only. No project lookup or client-controlled fields."""
    binary = profile["engine"]
    require(Path(binary).is_absolute(), "invalid_identity")
    child = subprocess.run([binary, flag], cwd=profile["repository"], env={},
                           input=canonical(facts) + b"\n", capture_output=True, timeout=1)
    require(child.returncode == 0, "dispatch_failed")
    answer = json.loads(child.stdout)
    if "Err" in answer:
        raise Stop(answer["Err"])
    return answer["Ok"]


def file_targets(event):
    tool = event["tool_name"]
    data = event["tool_input"]
    if tool in ("edit", "write"):
        return [data["path"]]
    if tool == "apply_patch":
        require(isinstance(data, str) or set(data) == {"command"}, "unverified_target")
        patch = data if isinstance(data, str) else data["command"]
        paths = []
        for header in patch.splitlines():
            if not header.lstrip().startswith("***"):
                continue
            if header in ("*** Begin Patch", "*** End Patch", "*** End of File"):
                continue
            match = re.fullmatch(r"\*\*\* (?:Update File|Add File|Delete File|Move to): (.+)", header)
            require(match is not None, "unverified_target")
            paths.append(match[1])
        require(paths, "unverified_target")
        return paths
    raise Stop("unverified_target")


def encode(result, raw_decision, start):
    if raw_decision:
        return 0, json.dumps(result)
    if result.get("warning"):
        return 0, json.dumps(dict(systemMessage=result["warning"]))
    if result["status"] == "unassisted":
        return 0, json.dumps(dict(systemMessage="CG unavailable. Continuing unassisted."))
    if result["status"] == "current":
        if not start:
            # Deliver new context to the solver before it retries the proposed edit.
            return 2, result["context"]
        return 0, json.dumps(dict(hookSpecificOutput=dict(hookEventName="UserPromptSubmit",
                                                        additionalContext=result["context"])))
    return 0, ""


def consult(profile_path, client, event, raw_decision):
    raw = read_admission(profile_path)
    profile = json.loads(raw)
    root = Path(profile["repository"])
    for field in ("session_id", "turn_id"):
        require(isinstance(event[field], str) and event[field])
    start = event["hook_event_name"] == "UserPromptSubmit"
    require(start or event["hook_event_name"] == "PreToolUse")
    turn = digest([client, event["session_id"], event["turn_id"]])
    state = profile_path.parent
    require(not state.is_relative_to(root) and state.stat().st_mode & 0o077 == 0)
    # One private directory per profile. Never persist prompts, model output or permissions.
    with lock(state):
        row = state / ("turn-" + digest([client, event["session_id"]]))
        previous = json.loads(read_admission(row)) if row.exists() else {}
        row.unlink(missing_ok=True)
        require(root.resolve(strict=True) == root and Path(event["cwd"]).resolve(strict=True) == root
                and Path.cwd().resolve() == root and profile["client"] == client, "foreign_workspace")
        if start:
            require(not TRIGGER.match(event["prompt"]), "inspection")
        else:
            require(previous.get("turn") == turn, "missing_turn")
        require(type(profile.get("enabled")) is bool, "invalid_identity")
        mode = policy(profile, "--resolve", kind=profile.get("kind", ""), enabled=profile["enabled"])
        if mode is None:
            require(start or previous.get("disabled"), "superseded")
            write_candidate(row, json.dumps(dict(turn=turn, disabled=True)))
            return encode({"status": "disabled"}, raw_decision, start)
        require(mode in ("mandatory", "advisory"), "invalid_identity")
        require(start or not previous.get("disabled"), "superseded")
        size = len(event["prompt"].encode()) if start else previous["size"]
        require(size <= 8192, "input_limit")
        prompt_id = digest(event["prompt"]) if start else previous["prompt_id"]
        if previous.get("turn") != turn:
            previous = {}
        if previous:
            require(previous.get("prompt_id") == prompt_id, "conflicting_retry")
        require(all(Path(profile[k]).is_absolute() for k in ("mcp", "engine", "admission")))
        targets = profile["targets"]
        require(isinstance(targets, list) and all(isinstance(t, str) for t in targets))
        for path in targets:
            require(path and str(Path(path)) == path and not Path(path).is_absolute()
                    and ".." not in Path(path).parts and (root / path).resolve() == root / path, "invalid_target")
        if not start:
            require(set(file_targets(event)) <= set(targets), "unverified_target")
        admission_path = Path(profile["admission"])
        admission = read_admission(admission_path)
        require(Path(os.fsdecode(git(root, "rev-parse", "--show-toplevel").rstrip(b"\n"))) == root,
                "foreign_workspace")
        identity = current(root, profile)
        mapping, resource, details, source = project(profile, root, json.loads(admission), identity)
        lookup_start = time.monotonic()
        lesson = recall(profile, mapping, root)
        # Preventive advice never changes the consultation key or edit decision.
        risk = lesson.pop("risk", None) if lesson else None
        lesson_id = digest(lesson) if lesson else None
        if previous and previous.get("lesson") != lesson_id:
            raise Stop("superseded")
        task = {k: profile[k] for k in ("issue", "requirements", "constraints", "tests")}
        task.update(client=client, turn=turn, workspace=scope_key(root, mapping),
                    branch=identity[0], revision=identity[1],
                    policy=digest([raw, admission, lesson_id] if lesson else [raw, admission]),
                    source_digest=source, evidence_id=resource["reference"]["digest"],
                    targets=sorted(set(targets)), mode=mode)
        request = dict(task=task, input_bytes=size, enabled=True,
                       previous=previous.get("key"))
        decision = decide(profile["engine"], root, request,
                          lambda: evidence(profile, mapping, root, resource, details, lesson))
        if decision["status"] == "stop":
            raise Stop(decision["reason"])
        require(decision["status"] in ("current", "reused", "unassisted"))
        require(current(root, profile) == identity and read_admission(profile_path) == raw
                and read_admission(admission_path) == admission, "stale")
        context = decision.get("context")
        metrics = None
        if decision["status"] == "current":
            scope = mapping["scope"]
            hit = json.loads(context.removeprefix("\nCG evidence only. No permissions. "))["lookup"]["status"] == "hit"
            metrics = dict(scope=mapping["canonical_scope"], workspace=str(root), issue=profile["issue"],
                           owner=dict(principal=mapping["principal"], client_owner=mapping["session_id"],
                                      workspace=scope["workspace_id"], project=scope["project_id"],
                                      binding=scope["binding_id"]),
                           hit=hit, lesson=bool(lesson and hit), reuse=0,
                           lookup_ms=int((time.monotonic() - lookup_start) * 1000))
        if decision["status"] == "reused":
            metrics = previous.get("metrics")
            if metrics and not start:
                metrics["reuse"] += 1
            context = previous["context"]
            require(context and digest(context) == previous["checksum"], "invalid")
            require(len(context.encode()) <= 4096, "context_limit")
            if start:
                decision.update(status="current", context=context)
        if decision["status"] == "unassisted":
            # Pi print and Codex exec can swallow their respective UI notices.
            # Refuse continuation before persisting a reusable turn on delivery loss.
            try:
                notify(state)
            except OSError as error:
                raise Stop("notice_unavailable") from error
        if not start and decision["status"] == "reused" and metrics and metrics.get("lesson"):
            warning = claim(profile, task["workspace"], root, lesson, risk)
            if warning:
                decision["warning"] = warning
        response = encode(decision, raw_decision, start)
        try:
            write_candidate(row, json.dumps(dict(turn=turn, size=size, prompt_id=prompt_id,
                                                 key=decision.get("key"), metrics=metrics, lesson=lesson_id,
                                                 context=context, checksum=digest(context))))
            require(time.monotonic() - START <= 5, "timeout")
            return response
        except Stop:
            row.unlink(missing_ok=True)
            raise


@contextmanager
def lock(state):
    fd = os.open(state, os.O_DIRECTORY | os.O_RDONLY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(fd)


def main():
    def timeout(*_):
        raise Stop("timeout")
    signal.signal(signal.SIGALRM, timeout)
    remaining = 5 - (time.monotonic() - START)
    require(remaining > 0, "timeout")
    signal.setitimer(signal.ITIMER_REAL, remaining)
    client, profile, *options = sys.argv[1:]
    require(options in ([], ["--decision"]))
    require(client in ("pi", "codex"))
    data = sys.stdin.buffer.read(1048577)
    require(len(data) <= 1048576, "input_limit")
    event = json.loads(data)
    status, output = consult(Path(profile).absolute(), client, event, client == "pi" or bool(options))
    if output:
        print(output, file=sys.stderr if status else sys.stdout, flush=True)
    return status


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print("CG consultation stopped:", str(error) if isinstance(error, Stop) else "dispatch_failed",
              file=sys.stderr)
        sys.exit(2)
