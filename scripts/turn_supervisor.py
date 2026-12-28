"""Serialized, no-tool question pilot. Only the trusted host can reach the solver."""
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from client_activation import Drift, canonical, encode, require
from codex_gateway_hook import TRIGGER


def send(process, frame):
    process.stdin.write(encode(frame) + b"\n")
    process.stdin.flush()


def receive(process):
    line = process.stdout.readline(65537)
    require(len(line) <= 65536 and line.endswith(b"\n"), "launcher_failed")
    return json.loads(line)


def evidence(binding):
    """Only operator-admitted Git identity or the current session boundary."""
    scope = binding["scope"]
    if scope["scope"] == "session":
        return dict(status="hit", binding=binding, id="session-scope",
                    excerpt="Only session context is available. No project facts are admitted.")
    revision = scope["revision"]
    return dict(status="hit", binding=binding, id="head-" + revision,
                excerpt="Current verified checkout revision " + revision.split(".")[0])


def warning():
    print("CG optional lookup unavailable. Continuing unassisted.", file=sys.stderr, flush=True)


def provider_input(body):
    for msg in body["input"]:
        content = msg.get("content", [])
        if not isinstance(content, str):
            content = "\n".join(part.get("text", "") for part in content)
        yield msg.get("role"), content


def codex_reply(text):
    item = dict(type="message", role="assistant", id="msg_done",
                content=[dict(type="output_text", text=text)])
    frames = [dict(type="response.created", response=dict(id="reply")),
              dict(type="response.output_item.done", output_index=0, item=item),
              dict(type="response.completed", response=dict(id="reply", status="completed", output=[item]))]
    return "".join("data: " + json.dumps(frame) + "\n\n" for frame in frames).encode()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        turn = self.server.turn
        try:
            self.connection.settimeout(5)
            size = int(self.headers["Content-Length"])
            require(0 < size <= 4_194_304, "invalid_frame")
            body = json.loads(self.rfile.read(size))
            if self.path == turn.path + "/hook":
                content = encode(turn.hook(body))
                content_type = "application/json"
            else:
                require(self.path == turn.path + "/v1/responses", "invalid_route")
                content = codex_reply(turn.solve(body))
                content_type = "text/event-stream"
        except Exception as error:
            if not turn.failure:
                turn.failure = str(error) if isinstance(error, Drift) else "dispatch_failed"
            self.send_error(403)
            return
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


class Turn:
    def __init__(self, owner, prompt, solver, turn_id, observe):
        self.owner, self.prompt, self.solver = owner, prompt, solver
        self.path = "/" + secrets.token_hex(24)
        self.id = turn_id
        self.observe = observe
        self.receipt = self.failure = self.context = None
        self.invoked = self.solved = False

    def fresh(self):
        require(time.monotonic_ns() <= self.deadline, "timeout")
        require(self.owner.scope() == self.project, "stale")

    def hook(self, event):
        require(not self.failure and not self.invoked and event["event"] == "UserPromptSubmit"
                and event["prompt"] == self.prompt, "invalid_callback")
        self.invoked = True
        self.deadline = time.monotonic_ns() + 5_000_000_000
        timer = threading.Timer(5, self.owner.process.kill)
        timer.start()
        try:
            return self.consult()
        finally:
            timer.cancel()

    def consult(self):
        self.project = self.owner.scope()
        process = self.owner.process
        send(process, dict(turn=self.id, original=self.prompt, project=self.project))
        frame = receive(process)
        if "read" in frame:
            self.binding = frame["read"]
            send(process, self.owner.lookup(self.binding))
            frame = receive(process)
        if "stage" in frame:
            self.fresh()
            require(frame["stage"] == self.binding, "stale")
            self.context = frame["context"]
            if frame["warning"]:
                self.owner.notify()
            send(process, True)
            frame = receive(process)
        if frame["decision"] == "stopped":
            raise Drift(frame["detail"])
        require(frame["decision"] == "ready" and self.context is not None
                and frame["detail"]["binding"] == self.binding, "invalid_receipt")
        self.receipt = frame["detail"]
        self.observe("decision", self.binding)
        self.fresh()
        return {"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": self.context}}

    def solve(self, body):
        require(self.invoked and self.receipt and not self.failure and not self.solved, "missing_callback")
        exit_file = self.owner.session.work / ("exit-" + self.id)
        require(exit_file.is_file() and exit_file.read_bytes() == b"0", "launcher_failed")
        self.fresh()
        messages = list(provider_input(body))
        users = [text for role, text in messages if role == "user"]
        contexts = [text for role, text in messages if role == "developer"]
        require(users and users[-1] == self.prompt, "changed_prompt")
        count = sum(text.count('"advisory":') for text in contexts)
        require(count == int(bool(self.context)) and
                (not self.context or sum(text.count(self.context) for text in contexts) == 1), "missing_delivery")
        self.observe("delivery", self.binding)
        require(time.monotonic_ns() <= self.deadline, "timeout")
        self.solved = True
        return self.solver(body)


class Owner:
    def __init__(self, session, process, git, lookup, notify):
        self.session, self.process, self.git = session, process, git
        self.lookup, self.notify = lookup, notify
        self.config = (session.home / "config.toml").read_text()
        self.settings = self.config
        self.registration = (session.home / "hooks.json").read_bytes()
        self.launcher_exit = None

    def scope(self):
        session = self.session
        session.current()
        registration = session.home / "hooks.json"
        require(registration.is_file() and registration.read_bytes() == self.registration
                and (session.home / "config.toml").read_text() == self.settings, "registration_drift")
        if not session.binding:
            return None
        root, head, branch = subprocess.check_output(
            [self.git, "--no-replace-objects", "-c", "core.fsmonitor=false", "rev-parse",
             "--show-toplevel", "HEAD", "--abbrev-ref", "HEAD"], cwd=session.workspace,
            env=session.env, stderr=subprocess.DEVNULL, timeout=2).decode().splitlines()
        require(Path(root) == session.workspace and re.fullmatch("[0-9a-f]{40,64}", head), "stale")
        revision = head + "." + hashlib.sha256(branch.encode()).hexdigest()
        return dict(workspace=session.binding, project=session.binding, revision=revision)

    def submit(self, prompt, solver, *, turn_id=None, observe=lambda *_: None):
        self.launcher_exit = None
        require(not TRIGGER.match(prompt), "inspection")
        require(0 < len(prompt.encode()) <= 8192, "input_limit")
        self.scope()
        turn = Turn(self, prompt, solver, turn_id or secrets.token_hex(32), observe)
        require(re.fullmatch("[a-f0-9]{64}", turn.id), "invalid_turn")
        session = self.session
        with HTTPServer(("127.0.0.1", 0), Handler) as server:
            server.turn = turn
            port = server.server_port
            url = f"http://127.0.0.1:{port}{turn.path}/v1"
            settings = f"""model_provider = "guarded"
model = "cg-pilot"
approval_policy = "never"
[windows]
sandbox = "unelevated"
[model_providers.guarded]
name = "guarded"
base_url = "{url}"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
[projects.{json.dumps(str(session.work))}]
trust_level = "trusted"
"""
            self.settings = settings + self.config
            (session.home / "config.toml").write_text(self.settings)
            worker = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
            worker.start()
            try:
                result = subprocess.run([*session.command, "exec", "--ephemeral", "--skip-git-repo-check",
                                         "--sandbox", "read-only", "-"], cwd=session.work,
                                        env=dict(session.env, CG_TURN_GATE=str(port) + turn.path,
                                                 CG_TURN_RESULT=turn.id, NO_PROXY="127.0.0.1"),
                                        input=prompt.encode(), capture_output=True, timeout=30)
            finally:
                server.shutdown()
                worker.join()
        marker = session.work / ("exit-" + turn.id)
        if marker.is_file():
            self.launcher_exit = int(marker.read_text())
            marker.unlink()
        require(not turn.failure, turn.failure)
        require(turn.invoked and turn.solved, "missing_callback")
        require(not result.returncode, "client_failed")
        return turn.receipt


@contextmanager
def supervise(session, *, git=None, lookup=evidence, notify=warning):
    """Use only with an operator-admitted, local text-only solver."""
    require(session.client == "codex" and session.turn_engine, "missing_turn_host")
    session.current()
    if session.binding:
        git = canonical(git)
        require(not git.is_relative_to(session.workspace), "untrusted_git")
    with subprocess.Popen([session.turn_engine], cwd=session.work, env=session.env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
        try:
            send(process, dict(client=session.client, session=session.session, mode=session.mode, policy=session.policy))
            yield Owner(session, process, git, lookup, notify)
        finally:
            process.kill()
