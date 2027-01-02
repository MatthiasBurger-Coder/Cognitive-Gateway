"""Local read-only operator surface. See docs/epic-20.md."""
import argparse
import hmac
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from dashboard_events import STATES, digest, journal, private_directory, read_private
from learning_report import report

VIEWS = ("live", "memory", "lessons", "decisions", "impact")
ASSETS = {"/": ("index.html", "text/html"), "/style.css": ("style.css", "text/css"),
          "/app.js": ("app.js", "text/javascript")}


def check(condition):
    if not condition:
        raise ValueError


def ref(value):
    check(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value))
    return value


def choice(value, options):
    check(value in options)
    return value


def timestamp(value):
    check(type(value) is int and 0 <= value <= int(time.time()) + 60)
    return value


def grant(directory):
    access = read_private(private_directory(directory) / "access.json")
    if type(access["expires"]) is not int or access["expires"] <= time.time():
        raise PermissionError
    ref(access["scope"])
    check(isinstance(access["views"], list) and set(access["views"]) <= set(VIEWS)
          and len(access["views"]) == len(set(access["views"])))
    return access


def project_events(rows, scope):
    unique = {}
    sessions = {}
    for row in rows:
        if row["scope"] != scope:
            continue
        turn, session = ref(row["turn"]), ref(row["session"])
        check(sessions.setdefault(turn, session) == session)
        at = timestamp(row["at"])
        source = choice(row["source"], ("hook", "pilot", "receipt", "verification", "diagnostic"))
        stage = choice(row["stage"], STATES)
        if stage in ("hit", "no_match"):
            check(source in ("pilot", "receipt"))
        if stage == "verified":
            check(source == "verification")
        if source == "diagnostic":
            check(stage in ("failed", "timeout", "denied", "unavailable", "reconnected"))
        key = (turn, source, stage, row.get("sequence", 0))
        check(type(key[-1]) is int and key[-1] >= 0)
        event = {"turn": turn, "session": session, "at": at, "source": source, "stage": stage, "sequence": key[-1]}
        if key not in unique or at < unique[key]["at"]:
            unique[key] = event
    # Stable ties preserve journal order. Random turn IDs have no temporal meaning.
    return sorted(unique.values(), key=lambda e: (e["at"], e["sequence"]))[-512:]


def add_lesson_details(item, row):
    item["review"] = choice(row["review"], ("pending", "approved", "rejected", "stale"))
    item["constraint"] = choice(row["constraint"], ("project", "revision", "task", "unknown"))
    item["capture"] = choice(row["capture"], ("complete", "interrupted", "recovered"))
    item["reviewed"] = timestamp(row["reviewed"]) if row.get("reviewed") is not None else None
    if item["reviewed"] is not None:
        check(item["reviewed"] >= item["at"])
    item["eligibility"] = choice(row.get("eligibility", "unknown"), ("eligible", "ineligible", "unknown"))
    if item["eligibility"] == "eligible":
        check(item["review"] == "approved" and item["reviewed"] is not None
              and item["capture"] != "interrupted" and item["constraint"] != "unknown"
              and "validation_ref" in item and "review_ref" in item
              and item["validation_ref"] != item["review_ref"])
    item["recalled"] = None
    if row.get("recalled") is not None and item["review"] == "approved":
        check(item["reviewed"] is not None and item["at"] <= item["reviewed"] <= row["recalled"])
        item["recalled"] = timestamp(row["recalled"])


def knowledge(rows, allowed, lesson=False):
    result = {}
    for row in rows:
        fields = ["id", "turn", "source", "revision"]
        if lesson:
            fields += ["outcome", "origin"]
            fields += [key for key in ("validation_ref", "review_ref") if key in row]
        if any(ref(row[k]) not in allowed for k in fields):
            continue
        if any(ref(item) not in allowed for item in row.get("requires", [])):
            continue
        item = {key: row[key] for key in fields}
        item["at"] = timestamp(row["at"])
        if lesson:
            add_lesson_details(item, row)
            key = item["outcome"], item["turn"]
        else:
            item["kind"] = choice(row["kind"], ("project", "git_cochange", "test_execution", "lesson"))
            item["reason"] = choice(row.get("reason", "unknown"),
                                    ("unknown", "task_match", "revision_match", "history", "verification"))
            item["freshness"] = choice(row["freshness"], ("current", "stale", "partial"))
            key = item["id"], item["turn"]
        check(result.setdefault(key, item) == item)
    return list(result.values())


def operator_read(verifier, profile, operation):
    if not verifier:
        raise PermissionError
    cmd = subprocess.run([verifier, operation, profile], stdin=subprocess.DEVNULL,
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=True, timeout=2)
    return json.loads(cmd.stdout)


def capture_status(directory, verifier, scope):
    profile = directory / "status.json"
    cfg = read_private(profile)
    check(digest(cfg["workspace"]) == scope)
    data = operator_read(verifier, profile, "--status")
    check(cfg == read_private(profile))
    state = choice(data["status"], (
        "capture_disabled", "writes_denied", "idle", "zero_eligible", "unknown",
        "acknowledgement_unconfirmed", "pending_review", "reviewed", "capture_expired",
        "capture_stalled", "capture_failed", "awaiting_capture", "wrong_schema",
        "store_unavailable", "disputed"))
    progress = data.get("last_progress")
    return {"status": state, "at": timestamp(progress) if progress is not None else None}


def decision(directory, verifier, selected, allowed, scope):
    turn, expected = ref(selected["turn"]), ref(selected["decision"])
    if not verifier or turn not in allowed or expected not in allowed:
        raise PermissionError
    profile = directory / "decision.json"
    cfg = read_private(profile)
    check(digest(cfg["workspace"]) == scope)
    record = read_private(Path(cfg["decision_record"]))
    check(record["task"] == ref(selected["task"]) and record["receipt"] == ref(selected["receipt"]))
    check(record["decision"] == expected)
    data = operator_read(verifier, profile, "--explain")
    check(data["version"] == 1 and data["decision"] == expected)
    check(cfg == read_private(profile) and record == read_private(Path(cfg["decision_record"])))
    direct = data.get("direct_observation")
    lookup = choice(data["lookup"], ("hit", "no_match", "unavailable"))
    return {"turn": turn, "decision": expected, "lookup": lookup,
            "direct": direct if direct and ref(direct) in allowed else None,
            "contributions": contributions(data, allowed) if lookup == "hit" else []}


def contributions(data, allowed):
    result = []
    seen = set()
    for c in data["contributions"]:
        keys = ("recommendation", "source", "revision")
        if not all(ref(c[k]) in allowed for k in keys):
            continue
        item = {k: c[k] for k in keys}
        check(item["recommendation"] not in seen)
        seen.add(item["recommendation"])
        item.update(stage="retrieved", influence="unknown")
        if c.get("presentation") in allowed:
            item.update(stage="presented", presentation=ref(c["presentation"]))
            if c.get("change") in allowed:
                item.update(change=ref(c["change"]), influence=choice(c["influence"], ("applied", "rejected")))
        result.append(item)
    return result


def impact(directory, scope, access):
    data = read_private(directory / "learning.json")
    check(data["scope"] == scope and data["manifest"]["version"] == "learning-v1")
    check(digest(data) == ref(access["learning_digest"]))
    metrics = report(data, ref(access["frozen"]))
    pairs = [{"client": p["client"], "seconds": p["seconds"][2], "tokens": p["tokens"][2]}
             for p in metrics["comparisons"] if p["seconds"][2] is not None and p["tokens"][2] is not None]
    return {"at": timestamp(data["at"]), "start": metrics["start"], "days": metrics["days"],
            "population": metrics["population"], "missing": metrics["missing"], "excluded": metrics["excluded"],
            "groups": metrics["groups"], "pairs": pairs,
            "unmatched": metrics["unmatched"] + len(metrics["comparisons"]) - len(pairs)}


def read_view(view, directory, access, bundle, allowed, verifier):
    scope = access["scope"]
    if view == "live":
        rows = [r for r in bundle.get("events", [])
                if r["turn"] in allowed and r["session"] in allowed]
        return project_events(journal(directory) + rows, scope)
    if view in ("memory", "lessons"):
        return knowledge(bundle[view], allowed, view == "lessons")
    if view == "decisions":
        return decision(directory, verifier, bundle["selected"], allowed, scope)
    if view == "impact":
        return impact(directory, scope, access)
    raise PermissionError


def snapshot(directory, scope, verifier=None):
    access = grant(directory)
    if access["scope"] != scope:
        raise PermissionError
    views = access["views"]
    allowed = {ref(r) for r in access.get("references", [])}
    result = {"scope": scope, "views": views, "expires": access["expires"], "unavailable": []}
    bundle = {}
    if "revision" in access and set(views).intersection(("live", "memory", "lessons", "decisions")):
        bundle = read_private(directory / "snapshot.json")
        check(bundle["scope"] == scope and bundle["revision"] == ref(access["revision"]))
        result.update(revision=bundle["revision"], observed=timestamp(bundle["at"]))
    for view in views:
        try:
            result[view] = read_view(view, directory, access, bundle, allowed, verifier)
        except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError,
                ArithmeticError, subprocess.SubprocessError):
            result["unavailable"].append(view)
    if "lessons" in views and access.get("capture_status") is True:
        try:
            result["capture"] = capture_status(directory, verifier, scope)
        except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError):
            result["unavailable"].append("capture")
    if grant(directory) != access or (bundle and read_private(directory / "snapshot.json") != bundle):
        raise PermissionError
    result["refreshed"] = int(time.time())
    return result


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        # Standard request logs could retain protected scope IDs.
        return

    def setup(self):
        super().setup()
        self.connection.settimeout(5)

    def reply(self, status, value, mime="application/json"):
        body = value if isinstance(value, bytes) else json.dumps(value, allow_nan=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; "
                         "connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
        self.end_headers()
        self.wfile.write(body)

    def check_origin(self):
        host = f"127.0.0.1:{self.server.server_port}"
        if (self.headers.get_all("Host") != [host]
                or self.headers.get("Sec-Fetch-Site") not in (None, "none", "same-origin")):
            raise PermissionError
        origins = self.headers.get_all("Origin", [])
        if origins:
            # Compare the incoming origin with this loopback listener. Never follow it.
            if len(origins) != 1 or urlsplit(origins[0]) != ("http", host, "", "", ""):
                raise PermissionError

    def visible_scopes(self):
        scopes = []
        for key, path in self.server.scopes.items():
            try:
                if grant(path)["scope"] == key:
                    scopes.append(key)
            except (OSError, ValueError, KeyError, TypeError):
                continue
        return scopes

    def do_GET(self):
        try:
            self.check_origin()
            if self.path in ASSETS:
                file, mime = ASSETS[self.path]
                return self.reply(200, (HERE / "dashboard" / file).read_bytes(), mime)
            if len(self.headers.get_all("Authorization", [])) != 1 or not hmac.compare_digest(
                                       self.headers.get("Authorization", "").encode(),
                                       ("Bearer " + self.server.token).encode()):
                raise PermissionError
            if self.path == "/v1/scopes":
                return self.reply(200, self.visible_scopes())
            key = self.path.removeprefix("/v1/snapshot/")
            if key not in self.server.scopes or self.path != "/v1/snapshot/" + key:
                raise PermissionError
            return self.reply(200, snapshot(self.server.scopes[key], key, self.server.verifier))
        except PermissionError:
            self.reply(403, {"error": "denied"})
        except Exception:
            self.reply(503, {"error": "unavailable"})


def serve(directories, port=0, verifier=None):
    scopes = {grant(path)["scope"]: path for path in directories}
    check(len(scopes) == len(directories))
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    server.token = secrets.token_urlsafe(32)
    server.scopes, server.verifier = scopes, verifier
    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", nargs="+", type=Path)
    parser.add_argument("--init-live", type=Path, metavar="CHECKOUT")
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--verifier", type=Path)
    args = parser.parse_args()
    if args.init_live:
        check(len(args.directories) == 1)
        directory = args.directories[0]
        root = args.init_live.resolve(strict=True)
        check((root / ".git").exists() and directory.is_absolute()
              and not directory.resolve().is_relative_to(root))
        directory.mkdir(mode=0o700)
        with (private_directory(directory) / "access.json").open("x") as f:
            os.fchmod(f.fileno(), 0o600)
            json.dump({"scope": digest(str(root)), "views": ["live"], "expires": int(time.time()) + 28800}, f)
        return
    if args.verifier:
        check(args.verifier.is_absolute() and args.verifier.resolve(strict=True) == args.verifier
              and args.verifier.name == "cg-verify-development")
    with serve(args.directories, args.port, args.verifier) as server:
        print(f"http://127.0.0.1:{server.server_port}", flush=True)
        print("Session key", server.token, file=sys.stderr, flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
