#!/usr/bin/env python3
"""Prepare a private local admission file with facts derived from a Git commit."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

from project_snapshot import (APP, MANAGED, FileKnowledge, Unavailable, canonical, digest, git, projected_facts,
                              task_snapshot, validate_dev_only)

from local_admission import locked_store, read_admission, task_candidate, write_candidate


SOURCE_URL = "https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob"


def situation(scope, revision, name, subject, value, path, evidence, *, origin=SOURCE_URL):
    source = f"git-{name}"
    fact, observation, report = (f"{prefix}-{name}" for prefix in ("fact", "observation", "evidence"))
    claim = {"fact": fact, "observations": [observation], "provenances": [source],
             "supporting_evidence": [report], "challenging_evidence": [],
             "polarity": "AFFIRMED", "value": value}
    entry = {"subject": subject, "status": "KNOWN", "polarity": "AFFIRMED",
             "value": value, "metadata": None, "diagnostics": [], "claims": [claim],
             "lineage": {"facts": [fact], "observations": [observation],
                         "provenances": [source], "evidence": [report]}}
    state = f"{name}-state"
    document = {
        "schema_version": "1.0",
        "context": {"id": f"{name}-context", "schema_version": "1.0"},
        "intent": None,
        "observed_state": {"id": state, "schema_version": "1.0", "entries": [entry], "diagnostics": []},
        "records": {
            "facts": [{"id": fact, "subject": subject, "polarity": "AFFIRMED",
                       "value": value, "observations": [observation]}],
            "observations": [{"id": observation, "subject": subject, "value": value,
                              "provenance": source, "occurred_at": None}],
            "provenances": [{"id": source, "source_kind": "GIT", "source_id": source,
                             "source_reference": f"{origin}/{revision}/{path}", "producer": "git",
                             "parent_provenance": [], "acquired_at": None, "source_timestamp": None}],
            "evidence": [{"id": report, "kind": "REPORT", "provenance": source, "occurred_at": None,
                          "summary": (f"Cargo manifest declarations in {path} at the pinned revision"
                                      if origin == SOURCE_URL else "Git workspace projection at the pinned revision"),
                          "content": {"kind": "INLINE", "value": evidence},
                          "links": [{"fact": fact, "relation": "SUPPORTS"}]}],
        },
        "situation": {"id": f"{name}-situation", "schema_version": "1.0", "observed_state_id": state,
                      "assessments": [], "diagnostics": [], "risks": [], "references": []},
    }
    reference = {"id": name, "contract": "cg.situation", "contract_version": "1.0",
                 "revision": revision, "digest": "sha256:" + digest(document)}
    return {"schema_version": "1.0", "scope": scope, "reference": reference, "document": document,
            "provenance": [{"reference": reference, "source_id": source, "source_revision": revision,
                            "freshness": "current", "sensitivity": "PUBLIC", "lineage": []}]}


def project_resources(repository, scope, revision):
    def manifest(path):
        return tomllib.loads(git(repository, "show", f"{revision}:{path}").decode())

    workspace_path = "Cargo.toml"
    workspace = manifest(workspace_path)["workspace"]
    members = workspace["members"]
    app_path = APP
    app = manifest(app_path)
    try:
        validate_dev_only(app, workspace)
    except Unavailable:
        raise ValueError(f"{app_path} at {revision} does not match the dev-only claim") from None

    return [
        situation(scope, revision, "cg-project-cargo-workspace", "workspace.cargo_member_count",
                  {"kind": "INTEGER", "value": len(members)}, workspace_path, ", ".join(members)),
        situation(scope, revision, "cg-project-cgsl-dev-edge", "architecture.application_cgsl_dev_only",
                  {"kind": "BOOLEAN", "value": True}, app_path,
                  '[dev-dependencies]\ngateway-cgsl = { path = "../gateway-cgsl" }'),
    ]


def snapshot_admission(admission, mapping, snapshot):
    resources = [r for r in mapping["resources"] if r["reference"]["id"] not in MANAGED]

    for name, (subject, value, path, details) in projected_facts(snapshot).items():
        evidence = canonical({"source_digest": snapshot["source_digest"], "facts": details}).decode()
        resources.append(situation(mapping["scope"], snapshot["revision"], name,
                                   subject, value, path, evidence, origin="git:" + snapshot["scope"]))
    mapping["resources"] = resources
    mapping["revision"] = "project-facts-" + digest({k: v for k, v in mapping.items() if k != "revision"})[:32]
    return canonical(admission)


def publish_task(args, repository, admission, mapping):
    if not Path(mapping["repository"]).is_absolute():
        raise ValueError("absolute repository required")
    if not all(isinstance(value, str) and value for value in (
            mapping["principal"], mapping["canonical_scope"], mapping["session_id"],
            *(mapping["scope"][k] for k in ("workspace_id", "project_id", "binding_id")))):
        raise ValueError("invalid mapping")
    if not args.store or args.store.resolve().is_relative_to(repository):
        raise ValueError("use a private snapshot store outside the checkout")
    if os.path.lexists(args.output) or args.output.resolve().is_relative_to(repository):
        raise ValueError("use a new task admission outside the checkout")
    with locked_store(args.store, writer=args.refresh) as publish:
        store = FileKnowledge(args.store, publish, repository, mapping)

        def prepare(snapshot):
            payload = snapshot_admission(admission, mapping, snapshot)
            if len(payload) >= 1_048_576:
                raise Unavailable("unknown")
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())

        snapshot = None
        try:
            with task_candidate(args.output) as stream:
                snapshot = task_snapshot(repository, store, args.refresh, prepare, allow_tsw=True)
        except OSError:
            if snapshot is None:
                raise
            print(json.dumps({"freshness": "unknown", "export": "failed",
                              "stored_generation": digest(snapshot)}))
            raise SystemExit(2) from None
    print(json.dumps({"freshness": "current", "revision": snapshot["revision"],
                      "scope": mapping["scope"], "source_digest": snapshot["source_digest"],
                      "generation": digest(snapshot), "references": [
                          r["reference"] for r in mapping["resources"] if r["reference"]["id"] in MANAGED]}))


def publish_pinned(args, repository, admission, mapping):
    # Batch input keeps the revision out of Git's command-line option parser.
    if not args.revision or args.revision.startswith("-") or any(c in args.revision for c in "\r\n\0"):
        raise ValueError("expected a single Git revision")
    request = (args.revision + "^{commit}\n").encode()
    result = git(repository, "cat-file", "--batch-check", stdin=request)
    match = re.fullmatch(rb"([0-9a-f]{40}|[0-9a-f]{64}) commit [0-9]+\n", result)
    if not match:
        raise ValueError("expected a Git commit")
    revision = match[1].decode()
    resources = project_resources(repository, mapping["scope"], revision)
    for resource in resources:
        if any(existing["reference"] == resource["reference"] and existing != resource
               for existing in mapping["resources"]):
            raise ValueError("existing resource conflicts with the generated reference")
    additions = [resource for resource in resources if resource not in mapping["resources"]]
    if additions:
        mapping["resources"].extend(additions)
        identity = {key: value for key, value in mapping.items() if key != "revision"}
        mapping["revision"] = "project-facts-" + digest(identity)[:32]
    payload = json.dumps(admission, ensure_ascii=False, indent=2) + "\n"
    write_candidate(args.output, payload)
    print(json.dumps([resource["reference"] for resource in resources], indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--revision")
    mode.add_argument("--refresh", action="store_true", help="Reconcile HEAD at task start")
    mode.add_argument("--current", action="store_true", help="Read only a clean matching generation")
    parser.add_argument("--store", type=Path, help="Private native Linux snapshot directory")
    parser.add_argument("--admission", type=Path, required=True)
    parser.add_argument("--session", required=True)
    parser.add_argument("--output", type=Path, required=True, help="New candidate file")
    args = parser.parse_args()
    try:
        repository = args.repository.resolve(strict=True)
        if Path(os.fsdecode(git(repository, "rev-parse", "--show-toplevel").rstrip())).resolve() != repository:
            raise ValueError("repository must be a Git checkout root")
        admission = json.loads(read_admission(args.admission))
        if admission["schema_version"] != 1:
            raise ValueError("expected admission schema version 1")
        matching = [mapping for mapping in admission["mappings"]
                    if Path(mapping["repository"]).resolve() == repository
                    and mapping["session_id"] == args.session]
        if len(matching) != 1:
            raise ValueError("expected exactly one mapping for the repository and session")
        mapping = matching[0]
        if args.refresh or args.current:
            publish_task(args, repository, admission, mapping)
            return
        publish_pinned(args, repository, admission, mapping)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.CalledProcessError) as error:
        if args.refresh or args.current:
            print(json.dumps({"freshness": str(error) if isinstance(error, Unavailable) else "unknown"}))
            parser.exit(2, "Project snapshot unavailable\n")
        parser.exit(2, f"Project facts could not be prepared: {error}\n")


if __name__ == "__main__":
    main()
