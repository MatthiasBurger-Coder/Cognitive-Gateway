import argparse
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


class QualificationProfile:
    FIXTURES = Path(__file__).resolve().parents[2]
    BIN = Path(os.environ.get("CG_QUALIFICATION_BIN_DIR", FIXTURES / "target/debug")).resolve()
    ISSUE = 307
    TARGET = "MatthiasBurger-Coder/migrationssystem"
    REF = "refs/heads/cg-epic08-271-release-qualification"
    EXPECTED = "c17773e7d193fcea1fa82f47b38afbf28a51c14e"
    ISSUE_PATH = f"/repos/MatthiasBurger-Coder/Cognitive-Gateway/issues/{ISSUE}"
    REF_PATH = f"/repos/{TARGET}/git/ref/heads/{REF.removeprefix('refs/heads/')}"
    NoRedirect = NoRedirect

    @staticmethod
    def json_bytes(value):
        return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()

    @staticmethod
    def digest(value):
        return hashlib.sha256(value).hexdigest()


pilot = QualificationProfile()
MARKER = ".cg-qualification/epic08-271.json"
GRAPHQL = "/graphql"
SHA = re.compile(r"[a-f0-9]{40}\Z")
MUTATION = """
mutation QualificationCommit($input: CreateCommitOnBranchInput!) {
  createCommitOnBranch(input: $input) { clientMutationId commit { oid } }
}
"""


def json_request(path, token, data=None, missing=False):
    marker_prefix = f"/repos/{pilot.TARGET}/contents/{MARKER}?ref="
    is_marker = path.startswith(marker_prefix) and SHA.fullmatch(path[len(marker_prefix):])
    if data is None and path not in (pilot.REF_PATH, pilot.ISSUE_PATH) and not is_marker:
        raise ValueError("unapproved provider read")
    if data is not None and path != GRAPHQL:
        raise ValueError("unapproved provider write")
    request = urllib.request.Request(
        "https://api.github.com" + path, data=pilot.json_bytes(data) if data is not None else None,
        headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json",
                 "Content-Type": "application/json", "User-Agent": "cg-epic08-271-effects",
                 "X-GitHub-Api-Version": "2022-11-28"},
        method="GET" if data is None else "POST",
    )
    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), pilot.NoRedirect())
        with opener.open(request, timeout=5) as response:
            payload = response.read(98_305)
    except urllib.error.HTTPError as error:
        if missing and error.code == 404:
            return None
        raise
    if len(payload) > 98_304 or token.encode() in payload:
        raise ValueError("provider payload refused")
    return json.loads(payload)


def head(token):
    ref = json_request(pilot.REF_PATH, token)
    if ref["ref"] != pilot.REF or ref["object"]["type"] != "commit" or not SHA.fullmatch(ref["object"]["sha"]):
        raise ValueError("wrong remote ref")
    return ref["object"]["sha"]


def marker_at(token, commit):
    result = json_request(f"/repos/{pilot.TARGET}/contents/{MARKER}?ref={commit}", token, missing=True)
    if result is None:
        return None
    if result["path"] != MARKER or result["type"] != "file" or result["encoding"] != "base64":
        raise ValueError("unexpected marker shape")
    return json.loads(base64.b64decode("".join(result["content"].split()), validate=True))


def commit_change(token, expected, operation, remove=False):
    if not SHA.fullmatch(expected) or not re.fullmatch(r"[a-f0-9]{32}", operation):
        raise ValueError("invalid pinned write")
    if head(token) != expected:
        raise ValueError("remote generation changed")
    marker = marker_at(token, expected)
    expected_marker = {"issue": pilot.ISSUE, "qualification": 271, "operation": operation}
    if remove:
        if marker is None or marker != expected_marker:
            raise ValueError("reset refused outside the verified pilot marker")
        changes = {"deletions": [{"path": MARKER}]}
    else:
        if marker is not None:
            raise ValueError("marker already exists")
        contents = base64.b64encode(pilot.json_bytes(expected_marker) + b"\n").decode()
        changes = {"additions": [{"path": MARKER, "contents": contents}]}
    mutation_id = operation + ("-reset" if remove else "")
    data = {"query": MUTATION, "variables": {"input": {
        "branch": {"repositoryNameWithOwner": pilot.TARGET, "branchName": pilot.REF.removeprefix("refs/heads/")},
        "expectedHeadOid": expected,
        "clientMutationId": mutation_id,
        "message": {"headline": f"#271 qualification: {'remove' if remove else 'write'} test marker"},
        "fileChanges": changes,
    }}}
    response = json_request(GRAPHQL, token, data)
    if response.get("errors"):
        error = response["errors"][0]
        # Report only fixed/structured information, never a provider message.
        raise ValueError("GitHub mutation rejected: " + ("forbidden" if error.get("type") == "FORBIDDEN" else "conflict or request error"))
    result = response["data"]["createCommitOnBranch"]
    commit = result["commit"]["oid"]
    if result["clientMutationId"] != mutation_id or not SHA.fullmatch(commit) or commit == expected:
        raise ValueError("unverified commit acknowledgement")
    return commit


def write_record(path, value):
    with path.open("x") as stream:
        stream.write(json.dumps(value) + "\n")
        stream.flush()
        os.fsync(stream.fileno())


def current_run(root):
    return json.loads((root / "current-run.json").read_bytes())


def observation(root, token, run):
    started = time.time()
    before_oid = head(token)
    ack_path = root / f"{run['operation']}-ack.json"
    ack = json.loads(ack_path.read_bytes()) if ack_path.exists() else None
    expected = ack["commit"] if ack else run["expected"]
    if before_oid != expected:
        raise ValueError("remote generation changed")
    issue = json_request(pilot.ISSUE_PATH, token)
    marker = marker_at(token, before_oid)
    if (issue["number"] != pilot.ISSUE or issue["url"] != "https://api.github.com" + pilot.ISSUE_PATH
            or not issue["updated_at"] or head(token) != before_oid):
        raise ValueError("snapshot drift or foreign issue")
    required_marker = {"issue": pilot.ISSUE, "qualification": 271, "operation": run["operation"]}
    if marker != (required_marker if ack else None):
        raise ValueError("remote marker differs from acknowledged effect")

    acquisition = {
        "phase": "after" if ack else "before", "operation": run["operation"],
        "issue_revision": issue["updated_at"], "issue_payload_sha256": pilot.digest(pilot.json_bytes(issue)),
        "repository": pilot.TARGET, "ref": pilot.REF, "commit": before_oid,
        "marker_present": marker is not None, "acquisition_id": uuid.uuid4().hex,
        "started_at_unix": started, "completed_at_unix": time.time(),
    }
    generation = pilot.digest(pilot.json_bytes(acquisition))
    acquisition["generation"] = generation
    write_record(root / f"{run['operation']}-{acquisition['phase']}.json", acquisition)
    fields = json.loads((root / "atomic-world.json").read_bytes())["fields"]
    fields.update(
        object="target-project", id=pilot.ISSUE, epoch=generation, revision=generation,
        first=True, second=marker is not None, one_bytes=len(pilot.json_bytes(issue)),
        one_version=acquisition["issue_revision"], two_bytes=len(before_oid), two_version=before_oid,
        hidden_bytes=1, hidden_version=acquisition["issue_payload_sha256"],
        change_id=before_oid if ack else "initialization",
    )
    return fields


def effect(root, token, run):
    operation = run["operation"]
    before = json.loads((root / f"{operation}-before.json").read_bytes())
    if before["commit"] != run["expected"] or before["marker_present"]:
        raise ValueError("write lacks the authorized Before basis")
    # A transport failure after this point is uncertain. Refuse any repeat.
    write_record(root / f"{operation}-attempt.json", run)
    commit = commit_change(token, run["expected"], operation)
    write_record(root / f"{operation}-ack.json", {"operation": operation, "commit": commit})
    return {"object": "target-project", "change_id": commit}


def dispatch(root, request):
    params = request.get("params", {})
    name = params.get("name")
    args = params.get("arguments")
    with (root / "calls.jsonl").open("a") as calls:
        calls.write(json.dumps({"name": name}) + "\n")
    token = os.environ["GITHUB_PERSONAL_ACCESS_TOKEN"]
    run = current_run(root)
    if name == "records.update" and args == {"query": "project"}:
        return effect(root, token, run)
    if name == "records.read" and args == {"number": pilot.ISSUE}:
        return observation(root, token, run)
    # Local fixture probes satisfy the unchanged qualification plan. Only the
    # registered root observation above contributes live Before/After.
    if name == "records.read" and args in ({"number": 270}, {"number": 272}):
        number = args["number"]
        world = json.loads((root / "atomic-world.json").read_bytes())
        return dict(world["fields"], id=number, revision=world["epoch"],
                    object={270: "object-one", 272: "object-two"}[number],
                    change_id="initialization")
    raise ValueError("operation outside pilot")


def serve(root):
    read_tool = json.loads((root / "wire-tool.json").read_bytes())
    write_tool = json.loads((root / "wire-effect.json").read_bytes())
    for line in sys.stdin:
        request = json.loads(line)
        if "id" not in request:
            continue
        method = request["method"]
        if method == "initialize":
            result = {"serverInfo": {"name": "observed-fixture", "version": "1.0.0"},
                      "protocolVersion": "2025-11-25", "capabilities": {"tools": {"listChanged": True}}}
        elif method == "tools/list":
            result = {"tools": [read_tool, write_tool]}
        elif method == "ping":
            result = {}
        elif method == "tools/call":
            try:
                data = dispatch(root, request)
                result = {"content": [], "structuredContent": data, "isError": False}
            except Exception as error:
                details = {"type": type(error).__name__, "status": getattr(error, "code", None)}
                if isinstance(error, ValueError):
                    details["reason"] = str(error) if str(error).startswith("GitHub mutation rejected: ") else "scope or generation validation"
                (root / "provider-error.json").write_text(json.dumps(details))
                result = {"content": [{"type": "text", "text": "PILOT_PROVIDER_DENIED"}], "isError": True}
        else:
            raise ValueError("unexpected method")
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)


class ControlledProposal(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        self.rfile.read(int(self.headers["Content-Length"]))
        proposal = {"result": False, "tools": [{"capability": "records.update", "arguments": {"query": "project"}}]}
        body = pilot.json_bytes({"model": "controlled-model", "choices": [
            {"finish_reason": "stop", "message": {"content": json.dumps(proposal)}},
        ]})
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


@contextmanager
def laboratory(checkpoint):
    if checkpoint is None:
        with tempfile.TemporaryDirectory(prefix="epic08-effects-") as directory:
            yield Path(directory), None, 0
        return
    metadata = json.loads((checkpoint / "checkpoint.json").read_bytes())
    launch = metadata["launch"]
    root = Path(metadata["original_root"]).resolve()
    assert root.parent == Path("/tmp") and root.name.startswith("epic08-effects-")
    assert not root.exists(), "original qualification runner still owns its sandbox"
    shutil.copytree(checkpoint / "sandbox", root)
    try:
        admission = json.loads(Path(launch[13]).read_bytes())
        endpoint = admission["mappings"][0]["sessions"]["observed_goal_runtime"]["proposal_model"]["endpoint"]
        port = urllib.parse.urlsplit(endpoint).port
        with (checkpoint / "sandbox.sql").open("rb") as dump:
            subprocess.run(
                ["docker", "exec", "-i", os.environ["CG_COGNITIVE_TEST_CONTAINER"],
                 "psql", "-q", "-v", "ON_ERROR_STOP=1", "-U", "cognitive_gateway", "-d", "cognitive_gateway"],
                stdin=dump, check=True, stdout=subprocess.DEVNULL,
            )
        (root / "store").touch(mode=0o600)
        (root / "store").write_text(os.environ["CG_COGNITIVE_TEST_DATABASE"])
        (root / "credentials.json").touch(mode=0o600)
        shutil.copyfile(checkpoint / "credential-metadata.json", root / "credentials.json")
        yield root, launch, port
    finally:
        shutil.rmtree(root)


class InstalledClient:
    """Deliver session commands through the installed Codex app-server."""

    def __init__(self, binary, root, launch):
        helper = pilot.FIXTURES / "tests/scripts/qualify-installed-codex.py"
        spec = importlib.util.spec_from_file_location("installed_qualification", helper)
        installed = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(installed)
        self.installed = installed
        self.metadata = root / "installed-mcp-initialize.json"
        version = subprocess.check_output([str(binary), "--version"], text=True, timeout=10).strip()
        if not version.startswith("codex-cli "):
            raise RuntimeError("Unknown installed client")
        launch = launch.copy()
        launch[launch.index("--client-name") + 1] = "codex-mcp-client"
        launch[launch.index("--client-version") + 1] = version.removeprefix("codex-cli ")
        home = root / "live-codex-home"
        home.mkdir()
        proxy = ["-i", sys.executable, str(helper), "--proxy-initialize", str(self.metadata),
                 str(pilot.BIN / "cg-mcp"), *launch]
        command = shutil.which("env")
        (home / "config.toml").write_text(
            "[mcp_servers.cognitive_gateway]\ncommand = " + json.dumps(command)
            + "\nargs = " + json.dumps(proxy)
            + "\nstartup_timeout_sec = 10\ntool_timeout_sec = 45\n[analytics]\nenabled = false\n"
        )
        self.app = installed.AppServer(binary, home)
        try:
            self.app.call("initialize", {"clientInfo": {"name": "cg_epic08_qualification", "version": "1.0"},
                                         "capabilities": {"experimentalApi": True}})
            self.app.notify("initialized")
            self.thread = self.app.call("thread/start", {
                "cwd": str(home), "ephemeral": True, "sandbox": "read-only", "approvalPolicy": "never",
                "baseInstructions": "EPIC-08 qualification: call only the explicit admitted session tools.",
            })["thread"]["id"]
            deadline = time.monotonic() + 15
            while True:
                status = self.app.call("mcpServerStatus/list", {"threadId": self.thread})
                server = next(item for item in status["data"] if item["name"] == "cognitive_gateway")
                if server["runtimeStatus"] != "starting" or time.monotonic() >= deadline:
                    break
                time.sleep(0.1)
            if server["runtimeStatus"] != "connected":
                raise RuntimeError("Installed client could not connect to the qualified gateway")
            installed.verify_catalog(server["tools"], sessions=True)
            self.identity = {"version": version, "binary_sha256": installed.native_identity(self.app.process)["sha256"],
                             "mcp_initialize": json.loads(self.metadata.read_bytes())}
        except BaseException:
            self.close()
            raise

    def initialize(self):
        return {"result": self.identity}

    def exchange(self, method, params):
        if method != "tools/call":
            raise ValueError("Unexpected client operation")
        return {"result": self.app.call("mcpServer/tool/call", {
            "threadId": self.thread, "server": "cognitive_gateway",
            "tool": params["name"], "arguments": params["arguments"],
        }, timeout=50)}

    def close(self):
        self.app.close()


def qualify(output, approval, codex, checkpoint=None):
    assert os.environ["CG_COGNITIVE_TEST_DATABASE"]
    os.environ["CG_QUALIFICATION_BIN_DIR"] = str(pilot.BIN)
    sys.path.insert(0, str(pilot.FIXTURES / "crates/gateway-daemon/tests/support"))
    import complete_before_session as before
    import model_proposal_session as model
    import procedure_reuse_fixture as procedures

    git = ["git", "-C", str(pilot.FIXTURES)]
    if subprocess.check_output([*git, "status", "--porcelain"], text=True):
        raise RuntimeError("The live pilot requires a clean release candidate")
    revision = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True).strip()
    binaries = {name: pilot.digest((pilot.BIN / name).read_bytes())
                for name in ("cg-local", "cg-mcp", "cg")}
    adapter_digest = pilot.digest(Path(__file__).read_bytes())
    token = subprocess.check_output(["gh", "auth", "token"], text=True).strip()
    assert token
    with laboratory(checkpoint) as (root, launch, port), \
            ThreadingHTTPServer(("127.0.0.1", port), ControlledProposal) as server:
        if checkpoint is None:
            launch, _, intent, _ = before.configure(
                root, original_input="Apply the approved marker to the registered test project for issue 307",
                issue_route=True, issue_number=pilot.ISSUE,
            )
            model.register(root, launch, f"http://127.0.0.1:{server.server_port}", "authorized-effect-after")
        admission_path = Path(launch[13])
        admission = json.loads(admission_path.read_bytes())
        entry = admission["mappings"][0]
        scope = entry["canonical_scope"]
        intent = entry["sessions"]["intent"]
        if checkpoint is None:
            profile = model.registered_target_capture(entry, intent)
            profile["issue_before"] = {"source": "observed.state", "number": pilot.ISSUE, "object": "target-project"}
            entry["sessions"]["semantic_clarification"] = profile
            entry["sessions"]["experience_retention_seconds"] = 3600
            admission_path.write_bytes(before.encoded(admission))
        else:
            profile = entry["sessions"]["semantic_clarification"]
        shutil.copyfile(__file__, root / "peer.py")
        credentials_path = root / "credentials.json"
        credentials = json.loads(credentials_path.read_bytes())
        credentials["profiles"]["records.local"]["environment"] = {"GITHUB_PERSONAL_ACCESS_TOKEN": token}
        credentials_path.chmod(0o600)
        credentials_path.write_bytes(before.encoded(credentials))
        environment = dict(before.legacy.canonical.CHILD_ENV)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        client = InstalledClient(codex, root, launch)
        assert "result" in client.initialize()

        def call(operation, **inputs):
            return before.legacy.call(client, {
                "schema_version": "2.0", "scope": entry["scope"], "operation": f"session.{operation}",
                "correlation": {"request_id": "migrationssystem-effect-pilot"},
                "execution": {"operating_mode": "DEVELOPMENT", "execution_profile": "FULL_PATH"}, "input": inputs,
            })["result"]

        def operator(session, decision):
            path = root / "operator.json"
            path.write_bytes(before.encoded({"session_id": session, "issuer": entry["principal"], "decision": decision}))
            result = subprocess.run(
                [str(before.BIN / "cg-local"), "--operation", "session.authority", "--request", str(path), *launch],
                capture_output=True, text=True, timeout=45, env=environment,
            )
            envelope = json.loads(result.stdout)
            if result.returncode:
                raise RuntimeError(f"operator {decision} rejected: {envelope.get('diagnostics')}")
            return envelope["result"]

        def run(expected, tag):
            assert head(token) == expected and marker_at(token, expected) is None
            operation = uuid.uuid4().hex
            (root / "current-run.json").write_bytes(pilot.json_bytes({"operation": operation, "expected": expected}))
            document = {"kind": "document", "contract": "cg.intent", "contract_version": "1.0", "document": intent}
            session = call("start", command_id=f"{tag}-start", intent=document)["session"]

            def advance(step):
                return call("continue", session_id=session["session"], expected_revision=session["revision"],
                            command_id=f"{tag}-{step}")

            response = advance("capture")
            session = response["session"]
            assert session["state"] == "pending_clarification"
            question = response["interaction"]["payload"]["questions"][0]
            session = call(
                "clarify", session_id=session["session"], expected_revision=session["revision"],
                command_id=f"{tag}-clarify", pending_id=session["pending"]["id"], answer={
                    "contract": "cg.clarification-answer", "contract_version": "2.0",
                    "question_id": question["id"], "value": {"kind": "TARGET", "value": profile["target"]},
                },
            )["session"]
            session = advance("model")["session"]
            session = advance("prepare")["session"]
            assert session["state"] == "pending_consent"
            assert not (root / f"{operation}-attempt.json").exists()
            receipt = operator(session["session"], "approve")["reference"]
            session = call(
                "approve", session_id=session["session"], expected_revision=session["revision"],
                pending_id=session["pending"]["id"], command_id=f"{tag}-consent",
                consent={"contract": "cg.consent-record", "contract_version": "2.0", "reference": receipt},
            )["session"]
            session = advance("dispatch")["session"]
            if session["state"] != "completed":
                raise RuntimeError(f"effect run terminal state: {session['state']}")
            journal = before.journal(scope)
            proof = procedures.retained(journal, session["final_evidence"])
            ack = json.loads((root / f"{operation}-ack.json").read_bytes())
            after = json.loads((root / f"{operation}-after.json").read_bytes())
            pre = json.loads((root / f"{operation}-before.json").read_bytes())
            assert ack["commit"] == after["commit"] == head(token)
            assert pre["commit"] == expected and pre["acquisition_id"] != after["acquisition_id"]
            assert after["marker_present"] and proof["after"] and proof["before"]
            return session, {"operation": operation, "commit": ack["commit"], "before": pre, "after": after,
                             "proof": proof, "consent": receipt, "session": session["session"]}

        record = {"issue": 271, "level": "LIVE_EFFECT_ISOLATED_QUALIFICATION_PROFILE",
                  "release_candidate": False, "model": "controlled loopback proposal provider",
                  "scope": scope, "repository": pilot.TARGET, "ref": pilot.REF, "marker": MARKER,
                  "revision": revision, "source_dirty": False, "binary_sha256": binaries,
                  "provider_script_sha256": adapter_digest, "installed_client": client.identity}
        try:
            pending = output.with_name("migrationssystem-procedure-awaiting-approval.json")
            if checkpoint is None:
                first, record["first_run"] = run(pilot.EXPECTED, "first")
                output.write_text(json.dumps(record, indent=2) + "\n")
                print("First effect completed with independent readback", flush=True)
                operator(first["session"], "record-experience")
                experience = operator(first["session"], "curate-experience")
                registration = procedures.approved_procedure(root, scope, entry, first, experience)
                version = registration["version"]
                write_record(pending, version)
                print(f"Procedure pending operator confirmation: {version['id']} {version['version']} {version['digest']}", flush=True)
            else:
                record = json.loads(output.read_bytes())
                version = json.loads(pending.read_bytes())
                if record["revision"] != revision or record["binary_sha256"] != binaries or record["provider_script_sha256"] != adapter_digest or record["installed_client"]["binary_sha256"] != client.identity["binary_sha256"]:
                    raise RuntimeError("Candidate changed since the first session")
                first = {"session": record["first_run"]["session"], "run": record["first_run"]["proof"]["run"]}
                registration = {"journal": str(root / "promotion.json"), "version": version,
                                "reference_session": first["session"]}
                assert head(token) == record["first_run"]["commit"]
            deadline = time.monotonic() + 1200
            while not approval.exists():
                if time.monotonic() >= deadline:
                    raise TimeoutError("procedure approval pending")
                time.sleep(2)
            assert json.loads(approval.read_bytes()) == version
            # The generated promotion journal is staging-only until the exact
            # version is approved. Attribute the approval event to this operator decision.
            promotion = Path(registration["journal"])
            event_log = json.loads(promotion.read_bytes())
            for event in event_log["events"]:
                if event["command"]["kind"] == "APPROVE":
                    event["metadata"]["actor"] = entry["principal"]
                    event["metadata"]["policy_decision"] = "qualification-operator-approval"
            promotion.write_bytes(before.encoded(event_log))
            entry["sessions"]["procedure"] = registration
            entry["sessions"]["semantic_clarification"] = model.registered_target_capture(entry, intent)
            entry["sessions"]["semantic_clarification"]["issue_before"] = profile["issue_before"]
            admission_path.write_bytes(before.encoded(admission))
            previous = record["first_run"]
            reset = commit_change(token, previous["commit"], previous["operation"], remove=True)
            assert head(token) == reset and marker_at(token, reset) is None
            record["reset_commit"] = reset
            record["procedure_approval"] = version
            output.write_text(json.dumps(record, indent=2) + "\n")
            follow, record["followup_run"] = run(reset, "followup")
            assert follow["run"] != first["run"]
            assert record["followup_run"]["proof"]["approved_procedure"] == version
            output.write_text(json.dumps(record, indent=2) + "\n")
            print("Procedure reuse completed with independent readback", flush=True)
        except Exception:
            path = root / "provider-error.json"
            if path.exists():
                print(path.read_text(), flush=True)
            attempt = root / "current-run.json"
            if attempt.exists():
                run_state = json.loads(attempt.read_bytes())
                op = run_state["operation"]
                output.with_suffix(".failure.json").write_text(json.dumps({
                    "operation": op, "scope": scope, "expected": run_state["expected"],
                    "write_attempted": (root / f"{op}-attempt.json").exists(),
                    "ack_saved": (root / f"{op}-ack.json").exists(),
                    "after_saved": (root / f"{op}-after.json").exists(),
                    "provider_error": json.loads(path.read_bytes()) if path.exists() else None,
                }, indent=2) + "\n")
            raise
        finally:
            client.close()
            server.shutdown()


if __name__ == "__main__":
    if len(sys.argv) == 2 and Path(sys.argv[1]).is_dir():
        serve(Path(sys.argv[1]))
    else:
        parser = argparse.ArgumentParser()
        parser.add_argument("--output", type=Path, required=True)
        parser.add_argument("--approval", type=Path, required=True)
        parser.add_argument("--codex", type=Path, required=True)
        parser.add_argument("--checkpoint", type=Path)
        args = parser.parse_args()
        qualify(args.output, args.approval, args.codex.resolve(strict=True), args.checkpoint)
