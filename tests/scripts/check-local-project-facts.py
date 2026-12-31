#!/usr/bin/env python3
"""Verify a published project's facts over the local Pi MCP binding."""

import argparse
import json
from pathlib import Path
import queue
import subprocess
import threading
import sys


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from local_admission import read_admission
from project_snapshot import MANAGED, canonical, clean_head, projected_facts, reconcile, scope_key

FACT_IDS = {"cg-project-cargo-workspace", "cg-project-cgsl-dev-edge"}


def verify(process, version, mapping, resources):
    replies = queue.Queue()

    def read_replies():
        for line in process.stdout:
            replies.put(line)
        replies.put(None)

    threading.Thread(target=read_replies, daemon=True).start()
    request_id = 0

    def exchange(method, params=None):
        nonlocal request_id
        frame = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            request_id += 1
            frame.update(id=request_id, params=params)
        process.stdin.write(json.dumps(frame) + "\n")
        process.stdin.flush()
        if params is None:
            return
        line = replies.get(timeout=35)
        if line is None:
            raise ValueError(f"{method}: MCP closed before responding")
        reply = json.loads(line)
        if reply.get("id") != request_id or "error" in reply:
            raise ValueError(f"{method}: MCP request failed")
        return reply["result"]

    exchange("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                            "clientInfo": {"name": "pi", "version": version}})
    exchange("notifications/initialized")
    scope = mapping["scope"]
    prefix = ("cg://workspaces/{workspace_id}/projects/{project_id}/"
              "bindings/{binding_id}/references").format(**scope)
    template = ROOT / "tests/fixtures/codex-v1/situation.inspect.request.json"
    for resource in resources:
        reference = resource["reference"]
        uri = prefix + "/{id}/{revision}/{digest}".format(**reference)
        result = exchange("resources/read", {"uri": uri})
        if json.loads(result["contents"][0]["text"]) != resource:
            raise ValueError(f"{reference['id']}: resource or provenance mismatch")

        request = json.loads(template.read_text(encoding="utf-8"))
        request["scope"] = scope
        request["input"]["situation"]["reference"] = reference
        request["correlation"]["request_id"] = reference["id"]
        result = exchange("tools/call", {"name": "cg_situation_inspect_v1", "arguments": request})
        response = result["structuredContent"]
        if (result["isError"] or response["status"] != "ok" or response["scope"] != scope
                or response["provenance"] != resource["provenance"]
                or response["result"]["canonical_result"]["document"] != resource["document"]
                or not any(trace["id"] == mapping["session_id"] and trace["revision"] == mapping["revision"]
                           for trace in response["explainability"])):
            raise ValueError(f"{reference['id']}: situation or provenance mismatch")
        entry = resource["document"]["observed_state"]["entries"][0]
        print(json.dumps({"id": reference["id"], "subject": entry["subject"], "value": entry["value"],
                          "source_revision": response["provenance"][0]["source_revision"],
                          "digest": reference["digest"], "session": mapping["session_id"]}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--admission", type=Path, required=True)
    parser.add_argument("--session", required=True)
    parser.add_argument("--revision", required=True, help="Full source commit from the published references")
    parser.add_argument("--client-version", required=True, help="Qualified Pi wire version")
    parser.add_argument("--snapshot", action="store_true")
    args = parser.parse_args()
    try:
        repository = args.repository.resolve(strict=True)
        config = json.loads(read_admission(args.admission))
        matching = [mapping for mapping in config["mappings"]
                    if Path(mapping["repository"]).resolve() == repository
                    and mapping["session_id"] == args.session]
        if len(matching) != 1:
            raise ValueError("expected exactly one mapping for the repository and session")
        mapping = matching[0]
        expected = FACT_IDS
        if args.snapshot:
            if clean_head(repository) != args.revision:
                raise ValueError("checkout changed since publication")
            snapshot = reconcile(repository, scope_key(repository, mapping), args.revision, None, allow_tsw=True)
            projection = projected_facts(snapshot)
            expected = set(projection)
        resources = [resource for resource in mapping["resources"]
                     if resource["reference"]["id"] in (MANAGED if args.snapshot else expected)
                     and (args.snapshot or resource["reference"]["revision"] == args.revision)]
        if ({resource["reference"]["id"] for resource in resources} != expected
                or len(resources) != len(expected)
                or any(resource["reference"]["revision"] != args.revision
                       or resource["provenance"][0]["source_revision"] != args.revision
                       or resource["provenance"][0]["freshness"] != "current"
                       for resource in resources)):
            raise ValueError("expected one set of current project facts at the requested commit")
        if args.snapshot:
            for resource in resources:
                records = resource["document"]["records"]
                evidence = json.loads(records["evidence"][0]["content"]["value"])
                subject, value, path, details = projection[resource["reference"]["id"]]
                entry, = resource["document"]["observed_state"]["entries"]
                source = f"git:{snapshot['scope']}/{args.revision}/{path}"
                if (evidence["source_digest"] != snapshot["source_digest"]
                        or records["provenances"][0]["source_reference"] != source
                        or entry["subject"] != subject or canonical(entry["value"]) != canonical(value)
                        or canonical(evidence["facts"]) != canonical(details)):
                    raise ValueError("snapshot disagrees with Git")
        scope = mapping["scope"]
        command = [str(args.binary.resolve()), "--client-name", "pi", "--client-version", args.client_version,
                   "--principal", mapping["principal"], "--session", args.session,
                   "--workspace", scope["workspace_id"], "--project", scope["project_id"],
                   "--binding", scope["binding_id"], "--admission", str(args.admission.absolute()),
                   "--cwd", str(repository), "--repository", str(repository)]
        with subprocess.Popen(command, env={}, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, encoding="utf-8") as process:
            try:
                verify(process, args.client_version, mapping, resources)
                process.stdin.close()
                if process.wait(timeout=10) != 0:
                    raise ValueError("MCP process failed")
            finally:
                if process.poll() is None:
                    process.kill()
    except (OSError, ValueError, KeyError, queue.Empty, subprocess.SubprocessError) as error:
        parser.exit(2, f"Project facts verification failed: {error}\n")


if __name__ == "__main__":
    main()
