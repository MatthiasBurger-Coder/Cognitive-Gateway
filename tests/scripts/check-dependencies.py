#!/usr/bin/env python3
"""Check Cargo's normalized dependencies, including aliases, targets and dev/build."""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FS_FIXTURES = {"gateway-application", "gateway-process", "gateway-registry"}
ALLOWED = {
    "gateway-catalog-fs": {"gateway-domain"},
    "gateway-cgsl": {"gateway-domain", "serde", "serde_json"},
    "gateway-domain": {"serde", "serde_json", "sha2"},
    "gateway-application": {"gateway-catalog-fs", "gateway-domain", "gateway-context", "gateway-process",
                            "gateway-policy", "gateway-registry", "gateway-cgsl", "hmac", "sha2", "serde", "serde_json"},
    "gateway-context": {"gateway-domain", "serde", "serde_json"},
    "gateway-process": {"gateway-catalog-fs", "gateway-domain", "serde", "serde_json", "sha2"},
    "gateway-policy": {"gateway-domain", "serde", "serde_json"},
    "gateway-registry": {"gateway-catalog-fs", "gateway-domain", "serde_json"},
    "gateway-daemon": {"gateway-catalog-fs", "gateway-domain", "gateway-application", "gateway-context", "gateway-cgsl",
                       "gateway-process", "gateway-policy", "gateway-registry",
                       "serde", "serde_json", "sha2", "postgres", "tokio", "rustix", "flate2",
                       "r2d2", "rustls", "tokio-postgres-rustls", "webpki-roots"},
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
            if name == "gateway-daemon" and target == "gateway-cgsl" and dependency.get("kind") is not None:
                raise ValueError("Daemon CGSL compiler requires a normal dependency")
            if name == "gateway-application" and target == "gateway-cgsl" and dependency.get("kind") != "dev":
                raise ValueError("CGSL application integration fixtures require a dev-only dependency")
            if name in FS_FIXTURES and target == "gateway-catalog-fs" and dependency.get("kind") != "dev":
                raise ValueError(f"Filesystem fixtures require a dev-only dependency: {name}")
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


def check_source(path, source):
    # Exclude only top-level inline test modules, never the rest of the file.
    production = re.sub(r"(?ms)^#\[cfg\(test\)\]\s*mod \w+\s*\{.*?^\}", "", source)
    forbidden = (r"\bfs\b|\bgateway_catalog_fs\b|"
                 r"\.\s*(?:exists|try_exists|is_file|is_dir|is_symlink|read_dir|symlink_metadata|read_link)\s*\(")
    if re.search(forbidden, production):
        raise ValueError(f"Filesystem access in core: {path}")


if __name__ == "__main__":
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], cwd=ROOT))
    check(metadata)
    for name in sorted(FS_FIXTURES | {"gateway-domain"}):
        for path in (ROOT / "crates" / name / "src").rglob("*.rs"):
            check_source(path, path.read_text(encoding="utf-8"))
    print("Cargo dependency graph passed (normal, dev, build and target dependencies)")
