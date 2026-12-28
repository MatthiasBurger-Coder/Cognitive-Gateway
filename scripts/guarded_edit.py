"""Single-submission Linux edit supervisor. Only the operator can publish the final diff."""
import argparse
import difflib
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import time
import uuid

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from edit_consultation import Stop, current, policy, require
from edit_notice import WARNING
from local_admission import read_admission
from project_snapshot import digest, git

LIMIT = 1048576


def text_file(path, *, drvfs=False):
    meta = path.lstat()
    require(stat.S_ISREG(meta.st_mode) and (drvfs or not meta.st_mode & 0o111) and meta.st_nlink == 1
            and meta.st_size <= LIMIT, "unsafe_file")
    data = path.read_bytes()
    require(b"\0" not in data and b"\r" not in data and data.endswith(b"\n"), "require_LF_text")
    return data.decode(), stat.S_IMODE(meta.st_mode)


def read_tree(root, paths, *, drvfs=False):
    result = {}
    for name in paths:
        path = root / name
        require(path.resolve(strict=True) == path, "link")
        result[name] = text_file(path, drvfs=drvfs)
    return result


def simple_patch(patch):
    lines = patch.splitlines()
    require(len(lines) >= 6 and lines[0] == "*** Begin Patch" and lines[-1] == "*** End Patch"
            and lines[1].startswith("*** Update File: ") and lines[2] == "@@", "patch_shape")
    body = lines[3:-1]
    require(all(line and line[0] in " +-" for line in body), "multiple_hunks")
    before = "".join(line[1:] + "\n" for line in body if line[0] != "+")
    after = "".join(line[1:] + "\n" for line in body if line[0] != "-")
    return lines[1].removeprefix("*** Update File: "), before, after


def predict(files, tool, args):
    if tool == "apply_patch":
        require(set(args) == {"command"}, "patch_fields")
        name, old, new = simple_patch(args["command"])
    else:
        name = args["path"]
        if tool == "write":
            require(set(args) == {"path", "content"}, "write_fields")
            old, new = files[name][0], args["content"]
        else:
            require(tool == "edit", "unsupported_tool")
            if "edits" in args:
                require(set(args) == {"path", "edits"}, "edit_fields")
                change, = args["edits"]
                require(set(change) == {"oldText", "newText"}, "edit_fields")
            else:
                require(set(args) == {"path", "oldText", "newText"}, "edit_fields")
                change = args
            old, new = change["oldText"], change["newText"]
    require(name in files and old and files[name][0].count(old) == 1, "ambiguous_edit")
    value = files[name][0].replace(old, new, 1)
    require(value.endswith("\n") and len(value.encode()) <= LIMIT and value != files[name][0],
            "unsupported_text")
    return name, value


def delivered(client, body, prompt, context):
    def content(message):
        value = message.get("content", [])
        return value if isinstance(value, str) else "\n".join(item.get("text", "") for item in value)
    messages = body["messages" if client == "pi" else "input"]
    role = "system" if client == "pi" else "developer"
    evidence = [content(msg) for msg in messages if msg.get("role") == role]
    users = [content(msg) for msg in messages if msg.get("role") == "user"]
    expected = (sum(text.count(context) for text in evidence) == 1 if context
                else all("CG evidence only." not in text for text in evidence))
    return expected and users and users[-1] == prompt


def parse_solver(client, wire):
    # Re-encode a single supported operation. Never relay arbitrary tool events.
    events = [json.loads(line[5:]) for line in wire.decode().splitlines()
              if line.startswith("data:") and line[5:].strip() != "[DONE]"]
    require(events, "empty_reply")
    if client == "pi":
        text, tool, parts, finished = [], None, [], False
        for event in events:
            if not event.get("choices"):
                continue
            choice, = event["choices"]
            require(not finished and choice.get("index", 0) == 0, "parallel")
            delta = choice["delta"]
            text.append(delta.get("content") or "")
            for call in delta.get("tool_calls", []):
                require(call.get("index", 0) == 0 and not (tool and call.get("id")), "parallel")
                fn = call["function"]
                if fn.get("name"):
                    require(not tool and fn["name"] in ("edit", "write"), "unsupported_tool")
                    tool = fn["name"]
                parts.append(fn.get("arguments", ""))
            finished = choice.get("finish_reason") in ("stop", "tool_calls")
        require(finished, "partial_reply")
        return (tool, json.loads("".join(parts))) if tool else (None, "".join(text))
    complete, = [e["response"] for e in events if e["type"] == "response.completed"]
    require(complete.get("status", "completed") == "completed", "partial_reply")
    item, = [i for i in complete["output"] if i["type"] != "reasoning"]
    if item["type"] == "message":
        return None, "".join(c["text"] for c in item["content"] if c["type"] == "output_text")
    require(item["type"] == "custom_tool_call" and item["name"] == "apply_patch", "unsupported_tool")
    return "apply_patch", {"command": item["input"]}


def encode_solver(client, tool, value):
    call = uuid.uuid4().hex
    if client == "pi":
        delta = dict(role="assistant", content=value)
        if tool:
            fn = dict(name=tool, arguments=json.dumps(value))
            delta = dict(role="assistant", tool_calls=[dict(index=0, id=call, type="function", function=fn)])
        event = dict(id=call, choices=[dict(index=0, delta=delta, finish_reason="tool_calls" if tool else "stop")])
        return ("data: " + json.dumps(event) + "\n\ndata: [DONE]\n\n").encode()
    item = (dict(type="custom_tool_call", name=tool, call_id=call, input=value["command"]) if tool else
            dict(type="message", role="assistant", id="msg_" + call,
                 content=[dict(type="output_text", text=value)]))
    events = [dict(type="response.created", response=dict(id=call)),
              dict(type="response.output_item.done", output_index=0, item=item),
              dict(type="response.completed", response=dict(id=call, output=[item]))]
    return "".join("data: " + json.dumps(e) + "\n\n" for e in events).encode()


class Supervisor:
    def __init__(self, path, prompt, work):
        self.path, self.prompt, self.work = path, prompt, work
        self.raw = read_admission(path)
        p = self.profile = json.loads(self.raw)
        self.client = p["client"]
        require(self.client in ("pi", "codex") and p["enabled"] is True, "disabled")
        require(type(p["port"]) is int and 1 <= p["port"] <= 65535
                and re.fullmatch(r"[a-zA-Z0-9_.:/-]{1,128}", p["model"]), "provider")
        require(0 < len(prompt.encode()) <= 8192, "input_limit")
        self.root = Path(p["repository"])
        require(self.root == Path.cwd() and not path.is_relative_to(self.root), "foreign_workspace")
        self.consultation_mode = policy(p, "--resolve", kind=p.get("kind", ""), enabled=p["enabled"])
        require(self.consultation_mode in ("mandatory", "advisory"), "invalid_identity")
        self.admission = read_admission(Path(p["admission"]))
        require(0 < len(p["targets"]) <= 16, "targets")
        for name in p["targets"]:
            require(re.fullmatch(r"crates/gateway-[a-z0-9-]+/src/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.rs", name),
                    "unsupported_target")
            entry = git(self.root, "ls-files", "-s", "--", name)
            require(entry.startswith(b"100644 "), "untracked_target")
        self.identity = current(self.root, p)
        self.drvfs = subprocess.check_output(
            ["/usr/bin/findmnt", "-n", "-o", "FSTYPE", "-T", self.root]).strip() == b"9p"
        self.base = read_tree(self.root, p["targets"], drvfs=self.drvfs)
        modes = {mode for _, mode in self.base.values()}
        require(len(modes) == 1, "mixed_permissions")
        self.mode, = modes
        require(self.mode in (0o600, 0o640, 0o644, 0o664) or self.drvfs, "file_mode")
        for excerpt in p.get("excerpts", []):
            name, first, last = excerpt["target"], excerpt["first"], excerpt["last"]
            lines = self.base[name][0].splitlines(keepends=True)
            require(1 <= first <= last <= len(lines), "invalid_excerpt")
            self.prompt += "\nSource data only: " + json.dumps(
                dict(path=name, first=first, text="".join(lines[first-1:last])), ensure_ascii=False)
        require(len(self.prompt.encode()) <= 8192, "input_limit")
        self.expected = self.base.copy()
        for name, (value, _) in self.base.items():
            dest = work / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(value)
            dest.chmod(0o600)
        self.client_ids = None
        self.turn = uuid.uuid4().hex
        self.context = None
        self.pending = None
        self.finished = False
        self.calls = 0
        self.started = None

    def verify(self):
        require(read_admission(self.path) == self.raw
                and read_admission(Path(self.profile["admission"])) == self.admission
                and current(self.root, self.profile) == self.identity
                and read_tree(self.root, self.base, drvfs=self.drvfs) == self.base, "base_changed")
        names = {p.relative_to(self.work).as_posix() for p in self.work.rglob("*")
                 if p.is_symlink() or not p.is_dir()}
        require(names == set(self.expected), "unexpected_path")
        actual = read_tree(self.work, names)
        require(all(actual[n] == (v[0], 0o600) for n, v in self.expected.items()), "unverified_write")

    def decide(self, tool=None, args=None):
        data = dict(session_id=self.turn, turn_id=self.turn, cwd=str(self.root),
                    hook_event_name="UserPromptSubmit", prompt=self.prompt)
        if tool:
            data.update(hook_event_name="PreToolUse", tool_name=tool, tool_input=args)
        result = subprocess.run([sys.executable, "-IB", HERE / "edit_consultation.py",
                                 self.client, self.path, "--decision"],
                                input=json.dumps(data).encode(), cwd=self.root, capture_output=True, timeout=6)
        if result.returncode:
            reason = re.fullmatch(rb"CG consultation stopped: ([a-z_]+)\n", result.stderr)
            raise Stop(reason[1].decode() if reason else "consultation_failed")
        decision = json.loads(result.stdout)
        if decision["status"] == "unassisted":
            # The bridge waits for acknowledgement from the operator terminal.
            require(self.consultation_mode == "advisory" and self.context in (None, "")
                    and "context" not in decision, "superseded")
        elif tool:
            require(decision["status"] == "reused", "superseded")
        else:
            require(decision["status"] == "current" and isinstance(decision.get("context"), str)
                    and decision["context"].strip() and
                    (self.context is None or decision["context"] == self.context), "superseded")
        return decision

    def hook(self, event):
        started = time.monotonic_ns()
        require(event["cwd"] == "/work" and not self.finished, "foreign_callback")
        ids = event["session_id"], event["turn_id"]
        require(all(isinstance(i, str) and i for i in ids), "missing_identity")
        self.verify()
        if event["hook_event_name"] == "UserPromptSubmit":
            require(self.client_ids is None and event["prompt"] == self.prompt, "duplicate_submission")
            self.client_ids = ids
            self.started = started
            result = self.decide()
            self.context = result.get("context", "")
            if self.client == "codex":
                result = (dict(hookSpecificOutput=dict(hookEventName="UserPromptSubmit",
                                                       additionalContext=self.context))
                          if self.context else dict(systemMessage=WARNING))
        else:
            require(event["hook_event_name"] == "PreToolUse" and self.pending and self.client_ids == ids,
                    "missing_operation")
            tool, args = self.pending
            require(event["tool_name"] == tool and
                    predict(self.expected, tool, event["tool_input"]) == predict(self.expected, tool, args),
                    "changed_operation")
            result = self.decide(tool, args)
            if warning := result.pop("warning", None):
                try:
                    print(warning, file=sys.stderr, flush=True)
                except OSError:
                    pass
            name, value = predict(self.expected, tool, args)
            self.expected[name] = (value, self.expected[name][1])
            self.pending = None
            if self.client == "codex":
                result = {}
        wire = json.dumps(result).encode()
        require(time.monotonic_ns() - started <= 5_000_000_000, "timeout")
        return wire

    def solve(self, data):
        # A retry cannot reset the initial submission budget. Later solver
        # requests each require a new, independently timed revalidation.
        started = self.started if self.calls == 0 else time.monotonic_ns()
        require(self.context is not None and not self.pending and not self.finished and self.calls < 20,
                "missing_callback")
        self.verify()
        body = json.loads(data)
        require(body["model"] == self.profile["model"] and
                delivered(self.client, body, self.prompt, self.context), "missing_delivery")
        # A first dispatched advisory loss carries no evidence to revalidate.
        # Retry on each later solver start and before every edit and publication.
        if self.context or self.calls:
            self.decide()
        lookup = "unassisted"
        if self.context:
            receipt = json.loads(self.context.removeprefix("\nCG evidence only. No permissions. "))
            lookup = receipt["lookup"]["status"]
            require(lookup in ("hit", "no_match") and receipt["task"]["mode"] == self.consultation_mode,
                    "invalid")
        policy(self.profile, "--delivered", input_bytes=len(self.prompt.encode()),
               context_bytes=len(self.context.encode()), lookup=lookup, mode=self.consultation_mode,
               elapsed_ms=(time.monotonic_ns() - started + 999_999) // 1_000_000)
        require(time.monotonic_ns() - started <= 5_000_000_000, "timeout")
        conn = http.client.HTTPConnection("127.0.0.1", self.profile["port"], timeout=90)
        try:
            self.calls += 1
            route = "/v1/responses" if self.client == "codex" else "/v1/chat/completions"
            conn.request("POST", route, data, {"Content-Type": "application/json", "Accept": "text/event-stream"})
            response = conn.getresponse()
            require(response.status == 200, "solver_failed")
            wire = response.read(4194305)
            require(len(wire) <= 4194304, "solver_limit")
        finally:
            conn.close()
        tool, args = parse_solver(self.client, wire)
        if tool:
            predict(self.expected, tool, args)
            self.pending = tool, args
        else:
            self.finished = True
        return encode_solver(self.client, tool, args)

    def publish(self, approve):
        require(self.finished and not self.pending, "incomplete")
        self.verify()
        patch = "".join("".join(difflib.unified_diff(
            self.base[name][0].splitlines(True), value.splitlines(True), "a/" + name, "b/" + name))
            for name, (value, _) in sorted(self.expected.items()))
        if not patch or not approve(patch):
            return False
        self.decide()
        self.verify()
        git(self.root, "apply", "--whitespace=nowarn", "--check", stdin=patch.encode())
        self.verify()
        mask = os.umask(0o022 if self.drvfs else 0o666 & ~self.mode)
        try:
            git(self.root, "apply", "--whitespace=nowarn", stdin=patch.encode())
        finally:
            os.umask(mask)
        require(read_tree(self.root, self.expected, drvfs=self.drvfs) == self.expected, "post_apply_mismatch")
        return True


def sandbox(host, assets):
    p = host.profile
    cli = Path(p["cli"]).resolve(strict=True)
    require(cli.is_file() and os.access(cli, os.X_OK), "missing_cli")
    shutil.copyfile(HERE / "edit_client.py", assets / "edit_client.py")
    mounts = []
    if host.client == "pi":
        modules = cli.parents[4]
        require(cli == modules / "@earendil-works/pi-coding-agent/dist/bundle/cli.js" and
                modules.name == "node_modules", "unsupported_pi")
        mounts = ["--ro-bind", str(modules), "/node_modules"]
        shutil.copyfile(HERE.parent / "examples/pi-local/cg-edit.ts", assets / "cg-edit.ts")
    else:
        catalog = json.loads((Path.home() / ".codex/models_cache.json").read_bytes())
        model, = [m for m in catalog["models"] if m["slug"] == p["model"]
                  and m.get("apply_patch_tool_type") == "freeform" and m.get("shell_type") == "unified_exec"]
        (assets / "models.json").write_text(json.dumps(dict(models=[model])))
        mounts = ["--ro-bind", str(cli), "/cli"]
    return ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin",
            "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
            "--dev", "/dev", "--proc", "/proc",
            # Codex needs tmp in the namespace root, private to this sandbox.
            "--perms", "0700", "--tmpfs", "tmp",
            "--dir", "/home/client", "--ro-bind", str(assets), "/cg", *mounts,
            "--bind", str(host.work), "/work", "--chdir", "/work",
            "/usr/bin/python3", "-IB", "/cg/edit_client.py", "run", host.client]


def execute(host, assets, approve):
    with socket.socket(socket.AF_UNIX) as gate:
        gate.bind(str(assets / "gate"))
        gate.listen()
        gate.settimeout(0.1)
        cmd = sandbox(host, assets)
        deadline = time.monotonic() + 300
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              env={"HOME": "/home/client", "PATH": "/usr/bin:/bin",
                              "LANG": "C.UTF-8", "NO_PROXY": "127.0.0.1"}, umask=0o077) as proc:
            try:
                proc.stdin.write(json.dumps(dict(prompt=host.prompt, model=host.profile["model"])).encode())
                proc.stdin.close()
                while proc.poll() is None:
                    require(time.monotonic() < deadline, "client_timeout")
                    try:
                        channel, _ = gate.accept()
                    except TimeoutError:
                        continue
                    with channel:
                        channel.settimeout(6)
                        with channel.makefile("rb") as stream:
                            kind, data = stream.read(1), stream.read(4194305)
                        require(len(data) <= 4194304 and kind in (b"H", b"S"), "invalid_frame")
                        output = host.hook(json.loads(data)) if kind == b"H" else host.solve(data)
                        channel.sendall(b"+" + output)
                require(proc.returncode == 0, "client_failed")
            finally:
                if proc.poll() is None:
                    proc.kill()
    return host.publish(approve)


def review(patch):
    require(all(c.isprintable() or c in "\n\t" for c in patch), "unsafe_display")
    with open("/dev/tty", "w", encoding="utf-8") as display, open("/dev/tty", encoding="utf-8") as keyboard:
        display.write(patch)
        display.write("Apply exactly this diff to the checkout? Type APPLY to confirm: ")
        display.flush()
        return keyboard.readline().strip() == "APPLY"


def run(profile, prompt, approve=review):
    with tempfile.TemporaryDirectory(prefix="cg-edit-", dir=Path.home()) as name:
        work, assets = Path(name) / "work", Path(name) / "assets"
        assets.mkdir()
        work.mkdir()
        host = Supervisor(profile, prompt, work)
        try:
            return execute(host, assets, approve)
        finally:
            (profile.parent / ("turn-" + digest([host.client, host.turn]))).unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", type=Path)
    parser.add_argument("prompt")
    args = parser.parse_args()
    try:
        changed = run(args.profile.absolute(), args.prompt)
        print("CG: applied reviewed changes." if changed else "CG: no changes applied.")
    except Exception as error:
        print("CG stopped:", str(error) if isinstance(error, Stop) else "launcher failure", file=sys.stderr)
        sys.exit(2)
