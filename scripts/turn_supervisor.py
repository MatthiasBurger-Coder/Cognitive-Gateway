"""Serialized, no-tool question pilot. Only the trusted host can reach the solver."""
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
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


def show_codex_summary(turn, reference=None):
    """Project only fixed labels and counts onto the managed terminal."""
    if turn.failure:
        message = {
            "denied": "Access denied. Stopped.",
            "unavailable": "Required lookup unavailable. Stopped.",
            "dispatch_failed": "Consultation failed. Stopped.",
        }.get(turn.failure)
    elif turn.solved and turn.receipt:
        status = turn.receipt["status"]
        if status == "hit":
            scope = "Project" if turn.project else "Session"
            message = f"{scope} facts delivered: {len(turn.receipt['evidence'])}. No suggestions reported."
        elif status == "no_match":
            message = "Lookup complete. No match."
        else:
            # Optional loss already required a visible warning during staging.
            return
    else:
        return
    if message:
        if reference:
            message += " Turn " + reference + "."
        try:
            print("CG |", message, file=sys.stderr, flush=True)
        except (OSError, ValueError):
            # A closed display cannot change a completed solver decision.
            pass


def provider_input(body, pi):
    for msg in body["messages" if pi else "input"]:
        content = msg.get("content") or []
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


BLOCKED_READ_PROBE = object()


def pi_reply(text):
    delta = dict(role="assistant", content=text)
    reason = "stop"
    if text is BLOCKED_READ_PROBE:
        reason = "tool_calls"
        function = dict(name="read", arguments='{"path":"absent"}')
        delta = dict(role="assistant", tool_calls=[dict(index=0, id="probe", type="function", function=function)])
    frame = dict(id="reply", choices=[dict(index=0, delta=delta, finish_reason=reason)])
    return b"data: " + encode(frame) + b"\n\ndata: [DONE]\n\n"


# Compare JSON types exactly (Python equality treats true and 1 as equal).
CODEX_TITLE_FORMAT = encode({
    "type": "json_schema", "name": "codex_output_schema", "strict": True,
    "schema": {"type": "object", "required": ["title"], "additionalProperties": False,
               "properties": {"title": {"type": "string", "minLength": 1, "maxLength": 36}}},
})


def codex_title_request(headers, body):
    """Recognize only the tool-free title request observed in Codex 0.180.0."""
    key = "x-codex-turn-metadata"
    values = headers.get_all(key, [])
    if len(values) != 1 or body.get("client_metadata", {}).get(key) != values[0]:
        return False
    metadata = json.loads(values[0])
    return (metadata.get("thread_source") == "thread_title"
            and body.get("tools") == []
            and encode(body.get("text", {}).get("format")) == CODEX_TITLE_FORMAT)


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
                if turn.solved and self.server.pending:
                    turn = self.server.turn = self.server.pending.pop()
                content = encode(turn.hook(body))
                content_type = "application/json"
            elif turn.owner.pi:
                require(self.path == turn.path + "/v1/chat/completions", "invalid_route")
                content = pi_reply(turn.solve(body))
                content_type = "text/event-stream"
            else:
                require(self.path == turn.path + "/v1/responses", "invalid_route")
                if turn.solved and codex_title_request(self.headers, body):
                    # Deny auxiliary work without attributing it to the completed answer.
                    self.send_error(403)
                    return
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
        self.continuation = False
        self.started = time.time()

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
        if frame["decision"] == "retry":
            raise Drift("retry")
        if frame["decision"] == "stopped":
            raise Drift(frame["detail"])
        require(frame["decision"] == "ready" and self.context is not None
                and frame["detail"]["binding"] == self.binding, "invalid_receipt")
        self.receipt = frame["detail"]
        self.observe("decision", self.binding)
        self.fresh()
        if self.owner.pi:
            return {"context": self.context}
        return {"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": self.context}}

    def solve(self, body):
        require(self.invoked and self.receipt and not self.failure and not self.solved, "missing_callback")
        exit_file = self.owner.session.work / ("exit-" + self.id)
        require(exit_file.is_file() and exit_file.read_bytes() == b"0", "launcher_failed")
        self.fresh()
        messages = list(provider_input(body, self.owner.pi))
        if self.owner.pi:
            last = body["messages"][-1]
            if self.continuation:
                require(last["role"] == "tool" and last["tool_call_id"] == "probe", "unexpected_tool")
            else:
                require(last["role"] == "user", "changed_prompt")
        users = [text for role, text in messages if role == "user"]
        contexts = [text for role, text in messages if role == ("system" if self.owner.pi else "developer")]
        require(users and users[-1] == self.prompt, "changed_prompt")
        count = sum(text.count('"advisory":') for text in contexts)
        require(count == int(bool(self.context)) and
                (not self.context or sum(text.count(self.context) for text in contexts) == 1), "missing_delivery")
        if not self.continuation:
            self.observe("delivery", self.binding)
        require(time.monotonic_ns() <= self.deadline, "timeout")
        answer = self.solver(body)
        if answer is BLOCKED_READ_PROBE:
            require(self.owner.pi and not self.continuation, "unexpected_tool")
            self.continuation = True
        else:
            self.solved = True
        return answer


def pi_interaction(command, cwd, env, turns, queued):
    """Wait for Pi's own disposition for both prompts before finishing the first response."""
    with subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL) as client:
        timer = threading.Timer(30, client.kill)
        timer.start()
        try:
            send(client, dict(type="prompt", id="first", message=turns[0].prompt))
            started = False
            while True:
                event = receive(client)
                if event["type"] == "agent_settled":
                    require(queued.is_set(), "missing_queue")
                    return
                if event["type"] != "response":
                    continue
                require(event["success"], "client_failed")
                if not started:
                    require(event["id"] == "first" and event["data"]["disposition"] == "started", "not_started")
                    started = True
                    send(client, dict(type="prompt", id="next", message=turns[1].prompt, streamingBehavior="followUp"))
                else:
                    require(event["id"] == "next" and event["data"]["disposition"] == "queued", "not_queued")
                    queued.set()
        finally:
            timer.cancel()
            client.kill()


class Owner:
    def __init__(self, session, process, git, lookup, notify, show_summary):
        self.session, self.process, self.git = session, process, git
        self.lookup, self.notify = lookup, notify
        self.pi = session.client == "pi"
        self.show_summary = show_summary and not self.pi
        if not self.pi:
            self.config = (session.home / "config.toml").read_text()
            self.settings = self.config
            self.registration = (session.home / "hooks.json").read_bytes()
        self.launcher_exit = None

    def scope(self):
        session = self.session
        session.current()
        if not self.pi:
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

    def prepare(self, prompt, solver, turn_id=None, observe=lambda *_: None):
        require(not TRIGGER.match(prompt), "inspection")
        require(0 < len(prompt.encode()) <= 8192, "input_limit")
        self.scope()
        turn = Turn(self, prompt, solver, turn_id or secrets.token_hex(32), observe)
        require(re.fullmatch("[a-f0-9]{64}", turn.id), "invalid_turn")
        return turn

    def submit(self, prompt, solver, *, turn_id=None, observe=lambda *_: None):
        self.launcher_exit = None
        return self.run([self.prepare(prompt, solver, turn_id, observe)])[0]

    def interactive(self, prompt, follow_up, solver):
        require(self.pi, "unsupported_mode")
        self.launcher_exit = None
        queued = threading.Event()

        def wait_for_queue(body):
            require(queued.wait(4), "missing_queue")
            return solver(body)

        return self.run([self.prepare(prompt, wait_for_queue), self.prepare(follow_up, solver)], queued)

    def run(self, turns, queued=None):
        session = self.session
        turn = turns[0]
        with HTTPServer(("127.0.0.1", 0), Handler) as server:
            server.turn = turn
            server.pending = turns[1:]
            for pending in server.pending:
                pending.path = turn.path
            port = server.server_port
            url = f"http://127.0.0.1:{port}{turn.path}/v1"
            command = self.configure(url)
            env = dict(session.env, CG_TURN_GATE=str(port) + turn.path, NO_PROXY="127.0.0.1",
                       CG_TURN_RESULT=",".join(t.id for t in turns))
            worker = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
            worker.start()
            try:
                if queued is not None:
                    pi_interaction(command + ["--mode", "rpc"], session.work, env, turns, queued)
                else:
                    result = subprocess.run(command + (["-p"] if self.pi else []), cwd=session.work, env=env,
                                            input=turn.prompt.encode(), capture_output=True, timeout=30)
            finally:
                server.shutdown()
                worker.join()
        for item in turns:
            self.check(item)
        if queued is None:
            require(not result.returncode, "client_failed")
        return [item.receipt for item in turns]

    def check(self, turn):
        self.launcher_exit = None
        marker = self.session.work / ("exit-" + turn.id)
        if marker.is_file():
            self.launcher_exit = int(marker.read_text())
            marker.unlink()
        reference = None
        if not self.pi and os.environ.get("CG_DASHBOARD_DIR") and turn.invoked:
            try:
                from dashboard_events import record
                stage = turn.failure or (turn.receipt and turn.receipt["status"])
                if stage in ("hit", "no_match", "optional_unavailable", "unavailable",
                             "denied", "timeout", "dispatch_failed"):
                    stage = {"optional_unavailable": "unavailable",
                             "dispatch_failed": "failed"}.get(stage, stage)
                    reference = record(self.session.workspace, self.session.session, turn.id,
                                       "pilot", ["submitted", stage], turn.started)
            except Exception:
                pass  # Telemetry cannot affect the receipt or failure decision.
        if self.show_summary:
            show_codex_summary(turn, reference)
        require(not turn.failure, turn.failure)
        require(turn.invoked and turn.solved, "missing_callback")

    def configure(self, url):
        session = self.session
        if self.pi:
            model = dict(baseUrl=url, api="openai-completions", apiKey="fixture",
                         models=[dict(id="cg-pilot", name="cg-pilot")])
            (session.home / "models.json").write_bytes(encode(dict(providers=dict(guarded=model))))
            return [*session.command, "--provider", "guarded", "--model", "cg-pilot", "--no-tools"]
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
        return [*session.command, "exec", "--ephemeral", "--skip-git-repo-check", "--sandbox", "read-only", "-"]


@contextmanager
def supervise(session, *, git=None, lookup=evidence, notify=warning, show_summary=True):
    """Use only with an operator-admitted, local text-only solver."""
    require(session.client in ("codex", "pi") and session.turn_engine, "missing_turn_host")
    session.current()
    if session.binding:
        git = canonical(git)
        require(not git.is_relative_to(session.workspace), "untrusted_git")
    with subprocess.Popen([session.turn_engine], cwd=session.work, env=session.env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
        try:
            send(process, dict(client=session.client, session=session.session, mode=session.mode, policy=session.policy))
            yield Owner(session, process, git, lookup, notify, show_summary)
        finally:
            process.kill()
