"""Installed Linux Codex thread qualification with a private ordinary overlay."""

import hashlib
import json
import os
import re
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
import time

runner = runpy.run_path(str(Path(__file__).with_name("qualify-ordinary-input.py")))
hook = runpy.run_path(str(runner["HOOK"]))
check = runner["check"]
digest = runner["digest"]
SEED = "Prüfe plan ohne Push."
FOLLOW = "Make it faster."
OTHER = "Check process."
CONFLICT = "Analyze projection and plan."


def prepare(home):
    installer = runpy.run_path(
        str(runner["HOOK"].with_name("install_codex_ordinary.py"))
    )
    _, args, options = hook["launcher"]()
    base = Path(options["--admission"])
    original = base.parent / "ordinary"
    local = home / "ordinary"
    local.mkdir()
    registry = original / "state/registry.json"
    for path in (
        base,
        original,
        registry,
        original / "token",
        original / "cg-prompt",
        original / "enabled.json",
    ):
        check(
            path.resolve() == path
            and path.stat().st_uid == os.getuid()
            and not path.stat().st_mode & 0o077
        )
    enabled = json.loads((original / "enabled.json").read_bytes())
    check(enabled["prompt_scope"] == "all-ordinary" and enabled["conversation_focus"])
    catalog = json.loads(registry.read_bytes())
    key = installer["MODEL"]
    entry = catalog["profiles"][key]
    model = entry["profile"]
    check(
        catalog["aliases"]["semantic-interpreter"] == key
        and entry["evidence"]["passed"]
        and model["lifecycle"] == "active"
        and model["qualification_status"] == "passed"
        and model["qualification_suite"] == "ordinary-candidate-v1"
    )
    source = base.read_bytes()
    doc = json.loads(source)
    mapping = hook["select_mapping"](doc, options)
    check("natural_language" not in mapping)
    mapping["natural_language"] = installer["profile"](
        mapping, source, model, int(time.time())
    )
    overlay = json.dumps(doc).encode()
    for name in ("token", "cg-prompt"):
        shutil.copy(original / name, local / name)
    installer["check_protocol"](hook, local / "cg-prompt", args, options, overlay)
    options["--admission"] = str(home / "admission.json")
    (home / "admission.json").write_bytes(source)
    (local / "admission.json").write_bytes(overlay)
    enabled.update(
        launch=options, admission_sha256=digest(source), overlay_sha256=digest(overlay)
    )
    (local / "enabled.json").write_text(json.dumps(enabled))
    check(hook["installed_ordinary"](options, SEED) == local)
    runner["install_probe"](home)
    (home / "case").write_text("thread")
    store = Path(mapping["sessions"]["store_file"])
    check(
        mapping["sessions"]["enabled"]
        and store.is_absolute()
        and store.resolve() == store
    )
    return mapping["canonical_scope"], (
        base,
        store,
        home / "admission.json",
        local / "admission.json",
        local / "enabled.json",
    )


def snapshot(scope, paths):
    import psycopg

    files = [
        (path.stat().st_mode, path.stat().st_mtime_ns, digest(path.read_bytes()))
        for path in paths
    ]
    # store_file is a DSN. Compare scoped journal revisions and row versions,
    # never fetch session payloads or consent key material.
    with psycopg.connect(
        paths[1].read_text().strip(),
        connect_timeout=5,
        options="-c default_transaction_read_only=on -c statement_timeout=5000",
    ) as db:
        rows = db.execute(
            """
            SELECT kind, revision, digest, xmin::text FROM cg_cognitive_journals WHERE scope = %s
            UNION ALL
            SELECT 'consent-key', NULL, NULL, xmin::text FROM cg_consent_keys WHERE scope = %s
            ORDER BY 1
        """,
            (scope, scope),
        ).fetchall()
    return files, rows


def main(home, codex):
    scope, paths = prepare(home)
    before = snapshot(scope, paths)
    for binary in (Path(codex), home / "ordinary/cg-prompt", runner["HOOK"]):
        with binary.open("rb") as stream:
            print(binary.name, hashlib.file_digest(stream, "sha256").hexdigest())
    sessions = {}
    turns = set()
    history = {}
    tool_sets = set()
    for label, prompt, expected in [
        ("A", SEED, "plan"),
        ("B", FOLLOW, "clarification"),
        ("A", FOLLOW, "plan"),
        ("A", OTHER, "process"),
        ("A", SEED, "plan"),
        ("A", CONFLICT, "conflict"),
        ("A", FOLLOW, "clarification"),
        ("A", SEED, "plan"),
        ("A", FOLLOW, "plan"),
        ("A", FOLLOW, "clarification"),
        ("A", SEED, "plan"),
        ("A", OTHER, "process"),
        ("A", SEED, "plan"),
        ("A", FOLLOW, "expired"),
        ("A", SEED, "plan"),
        ("A", FOLLOW, "replay"),
    ]:
        if expected in ("expired", "replay"):
            path = (
                home
                / "ordinary"
                / ("focus-" + hook["focus_digest"](sessions[label]) + ".json")
            )
            state = json.loads(path.read_bytes())
            check(
                state["focus"]["target"] == "plan"
                and state["focus"]["restrictions"] == ["no-push"]
            )
            if expected == "expired":
                state["focus"]["issued"] = int(time.time()) - 301
                state["focus"]["expires"] = int(time.time()) - 1
                path.write_text(json.dumps(state))
            else:
                (home / "replay").touch()
        observation = home / "observation"
        observation.unlink(missing_ok=True)
        (home / "tools").unlink(missing_ok=True)
        (home / "submission").unlink(missing_ok=True)
        requests, start, logs, reply = runner["execute"](
            home, codex, prompt, resume=sessions.get(label)
        )
        check(snapshot(scope, paths) == before)
        token = (home / "ordinary/token").read_bytes().strip()
        check(
            len(token) >= 16
            and token not in logs
            and token not in json.dumps(requests).encode()
        )
        check(reply == "Recorded.")
        ((when, items),) = requests
        tool_sets.add((home / "tools").read_text())
        check(len(tool_sets) == 1)
        record = json.loads(observation.read_bytes())
        check(sessions.setdefault(label, record["session"]) == record["session"])
        check(len(set(sessions.values())) == len(sessions))
        check(record["turn"] and record["turn"] not in turns)
        turns.add(record["turn"])
        check(
            all(
                i["type"] == "message"
                and set(i) <= {"type", "role", "id", "content"}
                and all(set(p) <= {"type", "text"} for p in i["content"])
                for i in items
            )
        )
        messages = [(i["role"], p["text"]) for i in items for p in i["content"]]
        check((home / "submission").read_text() == "1")
        assess(messages, record, prompt, expected, history.get(label, []))
        print(label, expected, round(1000 * (when - start)), record["operations"])
        history[label] = messages + [("assistant", reply)]
    check(len(list((home / "ordinary").glob("focus-*.json"))) == 2)
    print("Scoped journals, consent rows and admission files unchanged")


def assess(messages, record, prompt, expected, previous):
    if previous:
        check(messages[:-2] == previous)
    else:
        check(
            not any(
                "cg-canonical-task" in t
                or "task outline for this turn." in t
                or t in (SEED, FOLLOW, OTHER, CONFLICT)
                or r == "assistant"
                for r, t in messages[:-2]
            )
        )
    current = messages[-2:]
    user, (role, section) = current
    check(user == ("user", prompt) and role == "developer")
    check(record["source"] == digest(prompt.encode()))
    check(
        all(
            value not in section
            for value in [record["turn"], record["session"], *record.get("private", [])]
        )
    )
    if expected == "replay":
        check(record.get("injected") and record["operations"] == [])
        check(
            section
            == hook["render_ir"](
                hook["delivery_outcome"]("rejected", "binding_mismatch")
            )
        )
        return
    brief = record["brief"]
    outline = hook["render_outline"](brief)
    check(
        outline
        and not re.search(
            r'"(?:binding|session|session_start|start_session|authority|permissions|execution|granted|consent|tool_access)"\s*:',
            section,
        )
    )
    if expected == "conflict":
        check(record["operations"] == ["prompt.describe"])
        rejected = hook["delivery_outcome"]("rejected", "invalid_meaning")
        check(section == hook["render_ir"](rejected) + "\n" + outline)
        check(
            "no-push" not in outline
            and "focus_target" not in outline
            and "proposed" not in outline
        )
        return
    if expected in ("clarification", "expired"):
        check(record["operations"] == ["prompt.describe"] and section == outline)
        check(
            brief["interpretation"]
            == dict(
                status="clarification",
                intent="optimize",
                reference="conversation",
                restrictions=[],
            )
        )
        return
    check(
        record["operations"] == ["prompt.describe", "prompt.verify-delivery"]
        and record.get("verified") is True
        and record.get("bound") is True
    )
    check(section.count("<cg-canonical-task>") == 1)
    data = json.loads(
        section.split("<cg-canonical-task>")[1].split("</cg-canonical-task>")[0],
        object_pairs_hook=hook["unique_json"],
    )
    check(section == hook["render_ir"](data) + "\n" + outline)
    check(runner["fingerprint"](data) == record["expected"])
    outcome = data["outcome"]
    check(outcome["status"] == "validated" and set(outcome) == {"status", "task"})
    task = outcome["task"]
    check(
        task["target"]["kind"] == "ARTIFACT"
        and task["target"]["reference"]["id"] == expected
    )
    check(
        task["goal"]["outcome"]
        == ("improve-performance" if prompt == FOLLOW else "properties")
    )
    check("interpretation" not in brief and "rewrite" not in brief)
    check(not task["history"] and not task["constraints"])
    limit = dict(
        role="no-push",
        value=dict(kind="LITERAL", value=dict(kind="BOOLEAN", value=True)),
    )
    check(
        runner["fingerprint"](task["inputs"])
        == runner["fingerprint"]([limit] if expected == "plan" else [])
    )


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
        main(Path(tmp), sys.argv[1])
