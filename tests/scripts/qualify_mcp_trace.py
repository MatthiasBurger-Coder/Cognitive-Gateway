#!/usr/bin/env python3
"""Linux black-box MCP qualification. Run with a trusted cg-mcp binary path."""

from collections import Counter
import fcntl
import json
import os
from pathlib import Path
import resource
import select
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time

BINDING = ("--client-name codex --client-version 1.0 --principal operator "
           "--workspace workspace-example --project project-example --binding binding-example").split()
CANARY = "PRIVATE_MCP_529"
COUNT = 100
MODES = ("disabled", "stderr", "sampled", "mirror", "existing", "invalid", "relative",
         "full", "mirror_full", "blocked")


def limit_file():
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (0, 0))


def requests():
    yield "initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                         "clientInfo": {"name": "codex", "version": "1.0"}}
    yield "notifications/initialized", None
    yield "tools/call", {"name": CANARY, "arguments": {"prompt": CANARY, "model_output": CANARY}}
    yield CANARY, {"error": CANARY}
    for _ in range(COUNT):
        yield "ping", {}


def response(stream, limit=65536):
    deadline = time.monotonic() + 2
    data = bytearray()
    while not data.endswith(b"\n"):
        if not select.select([stream], [], [], max(0, deadline - time.monotonic()))[0]:
            raise TimeoutError
        chunk = os.read(stream.fileno(), 65537)
        if not chunk:
            break
        data.extend(chunk)
        if len(data) > limit:
            raise ValueError("oversized RPC reply")
    return data


def exchange(child, replies, samples):
    for index, (method, params) in enumerate(requests()):
        frame = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            frame.update(id=index, params=params)
        wire = json.dumps(frame).encode() + b"\n"
        start = time.perf_counter_ns()
        child.stdin.write(wire)
        if params is None:
            continue
        line = response(child.stdout)
        elapsed = (time.perf_counter_ns() - start) / 1000
        if not line:
            break
        reply = json.loads(line)
        if reply.get("jsonrpc") != "2.0" or reply.get("id") != index:
            raise ValueError("unexpected RPC response")
        # Only the server-generated transport correlation changes between runs.
        for key, field, name in (("result", "_meta", "cg/correlation_id"),
                                 ("error", "data", "correlation_id")):
            meta = reply.get(key, {}).get(field, {})
            if name in meta:
                meta[name] = "<correlation>"
        replies.append(reply)
        if method == "ping":
            samples.append(elapsed)


def check_methods(mode, methods, mirror):
    # The fixture has initialize, a notification, two excluded calls and COUNT pings.
    # Each fresh process starts with host sequence 1.
    expected = Counter()
    for request in [1, *range(5, COUNT + 5)]:
        if mode == "sampled" and request % 4:
            continue
        operations = ("delivery", "handle", "dispatch") if request == 1 else ("delivery", "handle")
        for span, operation in enumerate(operations, 1):
            for outcome in (None, "returned"):
                expected[request, span, operation, outcome] += 1
    actual = Counter((row["context"]["request"], row["span"], row["operation"], row["outcome"])
                     for row in methods)
    if actual != expected:
        raise ValueError(f"{mode}: unexpected, duplicate or missing method events")
    if mode == "mirror" and [json.loads(line) for line in mirror.splitlines()] != methods:
        raise ValueError("private mirror differs from stderr method stream")


def probe(binary, root, mode):
    path = root / mode
    if mode == "existing":
        path.write_bytes(b"keep")
    targets = {"stderr": "stderr", "blocked": "stderr", "full": "stderr",
               "relative": "relative.log", "invalid": str(root / "absent" / "log")}
    args = [] if mode == "disabled" else ["--method-log", targets.get(mode, str(path))]
    if mode == "sampled":
        args = ["--method-log", "stderr", "--method-sample-every", "4"]
    errors, replies, samples = [], [], []
    timed_out = False
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    peak_kib = None
    with open("/dev/full", "wb") as full, subprocess.Popen(
        [binary, *BINDING, *args], env={}, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=full if mode == "full" else subprocess.PIPE, bufsize=0,
        preexec_fn=limit_file if mode == "mirror_full" else None,
    ) as child:
        reader = None
        if mode == "blocked":
            fcntl.fcntl(child.stderr, fcntl.F_SETPIPE_SZ, 4096)
        elif child.stderr:
            reader = threading.Thread(target=lambda: errors.append(child.stderr.read()))
            reader.start()
        try:
            if mode != "relative":
                exchange(child, replies, samples)
                if len(samples) == COUNT:
                    status = Path(f"/proc/{child.pid}/status").read_text()
                    peak_kib = next(int(line.split()[1]) for line in status.splitlines()
                                    if line.startswith("VmHWM:"))
            child.stdin.close()
            child.wait(timeout=2)
        except (TimeoutError, subprocess.TimeoutExpired):
            timed_out = True
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            if reader:
                reader.join()
            elif child.stderr:
                errors.append(child.stderr.read())
        trailing = child.stdout.read()
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
    logs = b"".join(errors)
    mirror = path.read_bytes() if path.is_file() else b""
    if CANARY.encode() in logs + mirror or trailing:
        raise ValueError("leak or unexpected stdout")
    if mode == "existing" and mirror != b"keep":
        raise ValueError("changed existing file")
    if mode == "mirror" and (not mirror or path.stat().st_mode & 0o077):
        raise ValueError("private mirror missing or overexposed")
    if mode == "mirror_full" and (not path.is_file() or mirror):
        raise ValueError("mirror fault not exercised")
    events = Counter()
    methods = []
    for line in logs.splitlines():
        try:
            row = json.loads(line)
        except (json.JSONDecodeError, UnicodeDecodeError):
            events["diagnostic"] += 1
            continue
        if "span" in row:
            methods.append(row)
            events["start" if row["outcome"] is None else "terminal"] += 1
        elif row.get("event") in {"method_enter", "method_return", "method_error",
                                  "method_unwind", "local_call_finished"}:
            events[row["event"]] += 1
        else:
            events["other"] += 1
    if mode in ("stderr", "mirror", "sampled"):
        check_methods(mode, methods, mirror)
    result = dict(exit=child.returncode, timeout=timed_out, replies=len(replies),
                  child_cpu_ms=round(cpu * 1000, 2), peak_before_close_kib=peak_kib,
                  mirror_bytes=len(mirror), events=dict(events))
    starts = events["start"] + events["method_enter"]
    ends = sum(events[key] for key in ("terminal", "method_error", "method_return", "method_unwind"))
    if mode == "disabled" and (starts or ends):
        raise ValueError("method events emitted by default")
    if mode in ("stderr", "mirror", "sampled") and (not starts or starts != ends):
        raise ValueError("missing or unbalanced method events")
    if len(samples) == COUNT:
        result.update(median_us=round(statistics.median(samples), 1),
                      p95_us=round(sorted(samples)[94], 1),
                      ping_per_second=round(1e6 * COUNT / sum(samples)))
    return result, replies


def main(binary):
    failed = []
    with tempfile.TemporaryDirectory(dir=Path.home()) as directory:
        for mode in MODES:
            report, replies = probe(binary.resolve(), Path(directory), mode)
            if mode == "disabled":
                baseline = replies
                if len(replies) != COUNT + 3 or "result" not in replies[0] or any(
                    "result" not in reply for reply in replies[3:]
                ):
                    raise ValueError("invalid baseline")
            if mode == "relative":
                ok = report["exit"] == 2 and not (Path(directory) / "relative.log").exists()
            else:
                ok = replies == baseline and report["exit"] == 0
            print(json.dumps(dict(mode=mode, ok=ok, **report)), flush=True)
            if not ok:
                failed.append(mode)
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1])))
