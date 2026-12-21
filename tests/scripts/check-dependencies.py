#!/usr/bin/env python3
"""Check Cargo's normalized dependencies, including aliases, targets and dev/build."""
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ALLOWED = {
    "gateway-cgsl": {"gateway-domain", "serde", "serde_json"},
    "gateway-domain": {"serde", "serde_json", "sha2"},
    "gateway-application": {"gateway-domain", "gateway-context", "gateway-process",
                            "gateway-policy", "gateway-registry", "gateway-cgsl", "hmac", "sha2", "serde", "serde_json"},
    "gateway-context": {"gateway-domain", "serde", "serde_json"},
    "gateway-process": {"gateway-domain", "serde", "serde_json", "sha2"},
    "gateway-policy": {"gateway-domain", "serde", "serde_json"},
    "gateway-registry": {"gateway-domain", "serde_json"},
    "gateway-workflow": {"gateway-domain"},
    "gateway-daemon": {"gateway-domain", "gateway-application", "gateway-context",
                       "gateway-process", "gateway-policy", "gateway-registry",
                       "gateway-workflow", "serde", "serde_json", "sha2", "postgres", "tokio", "rustix", "flate2"},
}


def check(metadata):
    packages = {p["name"]: p for p in metadata["packages"]
                if p["id"] in metadata["workspace_members"]}
    if packages.keys() != ALLOWED.keys():
        raise ValueError("Workspace membership changed; review the architecture graph")
    graph = {}
    for name, package in packages.items():
        graph[name] = []
        for dependency in package["dependencies"]:
            target = dependency["name"]
            if name == "gateway-application" and target == "gateway-cgsl" and dependency.get("kind") != "dev":
                raise ValueError("CGSL application integration fixtures require a dev-only dependency")
            if target not in ALLOWED[name]:
                raise ValueError(f"Forbidden dependency: {name} -> {target}")
            if target in packages:
                expected = Path(packages[target]["manifest_path"]).parent.resolve()
                if Path(dependency.get("path", "")).resolve() != expected:
                    raise ValueError(f"Core dependency must use workspace source: {name} -> {target}")
                graph[name].append(target)
            elif dependency.get("path") or (dependency.get("source") or "").startswith("git+"):
                raise ValueError(f"Unreviewed dependency source: {name} -> {target}")
    def visit(name, active):
        if name in active:
            raise ValueError(f"Dependency cycle: {' -> '.join((*active, name))}")
        for target in graph[name]:
            visit(target, (*active, name))
    for name in graph:
        visit(name, ())


if __name__ == "__main__":
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], cwd=ROOT))
    check(metadata)
    print("Cargo dependency graph passed (normal, dev, build and target dependencies)")
