#!/usr/bin/env python3
"""Prepare a private local admission file with facts derived from a Git commit."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib


SOURCE_URL = "https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob"


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def git(repository, *args):
    return subprocess.check_output(["git", "-C", str(repository), *args])


def situation(scope, revision, name, subject, value, path, evidence):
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
                             "source_reference": f"{SOURCE_URL}/{revision}/{path}", "producer": "git",
                             "parent_provenance": [], "acquired_at": None, "source_timestamp": None}],
            "evidence": [{"id": report, "kind": "REPORT", "provenance": source, "occurred_at": None,
                          "summary": f"Cargo manifest declarations in {path} at the pinned revision",
                          "content": {"kind": "INLINE", "value": evidence},
                          "links": [{"fact": fact, "relation": "SUPPORTS"}]}],
        },
        "situation": {"id": f"{name}-situation", "schema_version": "1.0", "observed_state_id": state,
                      "assessments": [], "diagnostics": [], "risks": [], "references": []},
    }
    reference = {"id": name, "contract": "cg.situation", "contract_version": "1.0",
                 "revision": revision, "digest": "sha256:" + hashlib.sha256(canonical(document)).hexdigest()}
    return {"schema_version": "1.0", "scope": scope, "reference": reference, "document": document,
            "provenance": [{"reference": reference, "source_id": source, "source_revision": revision,
                            "freshness": "current", "sensitivity": "PUBLIC", "lineage": []}]}


def project_resources(repository, scope, revision):
    def manifest(path):
        return tomllib.loads(git(repository, "show", f"{revision}:{path}").decode())

    workspace_path = "Cargo.toml"
    workspace = manifest(workspace_path)["workspace"]
    members = workspace["members"]
    app_path = "crates/gateway-application/Cargo.toml"
    app = manifest(app_path)
    dependency = "gateway-cgsl"
    tables = [app, *app.get("target", {}).values()]
    uses = []
    for table in tables:
        for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, spec in table.get(kind, {}).items():
                if isinstance(spec, dict) and spec.get("workspace"):
                    spec = workspace["dependencies"][name]
                package = spec.get("package", name) if isinstance(spec, dict) else name
                if package == dependency:
                    uses.append((table is app, kind, name, spec))
    if uses != [(True, "dev-dependencies", dependency, {"path": "../gateway-cgsl"})]:
        raise ValueError(f"{app_path} at {revision} does not match the dev-only claim")

    return [
        situation(scope, revision, "cg-project-cargo-workspace", "workspace.cargo_member_count",
                  {"kind": "INTEGER", "value": len(members)}, workspace_path, ", ".join(members)),
        situation(scope, revision, "cg-project-cgsl-dev-edge", "architecture.application_cgsl_dev_only",
                  {"kind": "BOOLEAN", "value": True}, app_path,
                  '[dev-dependencies]\ngateway-cgsl = { path = "../gateway-cgsl" }'),
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--admission", type=Path, required=True)
    parser.add_argument("--session", required=True)
    parser.add_argument("--output", type=Path, required=True, help="New candidate file")
    args = parser.parse_args()
    try:
        repository = args.repository.resolve(strict=True)
        if Path(os.fsdecode(git(repository, "rev-parse", "--show-toplevel").rstrip())).resolve() != repository:
            raise ValueError("repository must be a Git checkout root")
        revision = git(repository, "rev-parse", "--verify", "--end-of-options",
                       f"{args.revision}^{{commit}}").decode().strip()
        admission = json.loads(args.admission.read_text(encoding="utf-8"))
        if admission["schema_version"] != 1:
            raise ValueError("expected admission schema version 1")
        matching = [mapping for mapping in admission["mappings"]
                    if Path(mapping["repository"]).resolve() == repository
                    and mapping["session_id"] == args.session]
        if len(matching) != 1:
            raise ValueError("expected exactly one mapping for the repository and session")
        mapping = matching[0]
        resources = project_resources(repository, mapping["scope"], revision)
        for resource in resources:
            if any(existing["reference"] == resource["reference"] and existing != resource
                   for existing in mapping["resources"]):
                raise ValueError("existing resource conflicts with the generated reference")
        additions = [resource for resource in resources if resource not in mapping["resources"]]
        if additions:
            mapping["resources"].extend(additions)
            identity = {key: value for key, value in mapping.items() if key != "revision"}
            mapping["revision"] = "project-facts-" + hashlib.sha256(canonical(identity)).hexdigest()[:32]
        payload = json.dumps(admission, ensure_ascii=False, indent=2) + "\n"
        with os.fdopen(os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600),
                       "w", encoding="utf-8", newline="\n") as output:
            output.write(payload)
        print(json.dumps([resource["reference"] for resource in resources], indent=2))
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(2, f"Project facts could not be prepared: {error}\n")


if __name__ == "__main__":
    main()
