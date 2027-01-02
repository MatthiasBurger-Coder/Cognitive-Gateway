"""Mutation tests for boundaries that text-only Cargo.toml scans can miss."""
import copy
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("dependencies", ROOT / "tests/scripts/check-dependencies.py")
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


class DependencyTests(unittest.TestCase):
    def setUp(self):
        self.metadata = {"workspace_members": list(guard.ALLOWED), "packages": [
            {"id": name, "name": name, "manifest_path": f"/repo/crates/{name}/Cargo.toml",
             "dependencies": []} for name in guard.ALLOWED]}

    def test_current_graph_and_all_dependency_kinds(self):
        for package in self.metadata["packages"]:
            for name in guard.ALLOWED[package["name"]]:
                package["dependencies"].append({"name": name, "source": "registry+crates.io",
                    **({"kind": "dev"} if (package["name"] == "gateway-application" and name == "gateway-cgsl")
                        or (package["name"] in guard.FS_FIXTURES and name == "gateway-catalog-fs") else {}),
                    **({"path": f"/repo/crates/{name}"} if name in guard.ALLOWED else {})})
        guard.check(self.metadata)
        for kind in [None, "dev", "build"]:
            for target in [None, 'cfg(windows)']:
                invalid = copy.deepcopy(self.metadata)
                invalid["packages"][0]["dependencies"].append(
                    {"name": "reqwest", "rename": "serde", "kind": kind, "target": target})
                with self.assertRaises(ValueError):
                    guard.check(invalid)

    def test_catalog_adapter_is_dev_only_and_core_has_no_direct_io(self):
        for owner in self.metadata["packages"]:
            if owner["name"] in guard.FS_FIXTURES:
                for kind in [None, "build"]:
                    owner["dependencies"] = [{"name": "gateway-catalog-fs", "kind": kind,
                                              "rename": "fixture", "target": "cfg(unix)"}]
                    with self.assertRaisesRegex(ValueError, "dev-only"):
                        guard.check(self.metadata)
                owner["dependencies"] = []
        fixture = "#[cfg(test)]\nmod tests {\n    use std::fs;\n}\n"
        guard.check_source("example.rs", fixture)
        for violation in ["use std::{fmt, fs};", "use std::fs as disk;", "tokio::fs::read(p)",
                          "path.is_file()", "gateway_catalog_fs::FileCatalog"]:
            with self.assertRaisesRegex(ValueError, "Filesystem access"):
                guard.check_source("example.rs", fixture + violation)

    def test_inference_decompression_stays_in_daemon(self):
        for package in self.metadata["packages"]:
            with self.subTest(crate=package["name"]):
                package["dependencies"] = [{"name": "flate2", "source": "registry+crates.io"}]
                if package["name"] == "gateway-daemon":
                    guard.check(self.metadata)
                else:
                    with self.assertRaisesRegex(ValueError, "Forbidden dependency"):
                        guard.check(self.metadata)
                package["dependencies"] = []

    def test_retired_workflow_crate_cannot_return_as_member_or_dependency(self):
        name = "gateway-workflow"
        self.assertNotIn(name, guard.ALLOWED)
        daemon = next(p for p in self.metadata["packages"] if p["name"] == "gateway-daemon")
        daemon["dependencies"] = [{"name": name, "rename": "engine", "source": "registry+crates.io"}]
        with self.assertRaisesRegex(ValueError, "Forbidden dependency"):
            guard.check(self.metadata)
        daemon["dependencies"].clear()
        self.metadata["workspace_members"].append(name)
        self.metadata["packages"].append({"id": name, "name": name, "dependencies": []})
        with self.assertRaisesRegex(ValueError, "Workspace membership changed"):
            guard.check(self.metadata)

    def test_daemon_cgsl_compiler_is_a_normal_dependency(self):
        daemon = next(p for p in self.metadata["packages"] if p["name"] == "gateway-daemon")
        for kind in ["dev", "build"]:
            daemon["dependencies"] = [{"name": "gateway-cgsl", "kind": kind,
                                       "path": "/repo/crates/gateway-cgsl"}]
            with self.assertRaisesRegex(ValueError, "normal dependency"):
                guard.check(self.metadata)

    def test_cgsl_application_edge_is_dev_only(self):
        application = next(p for p in self.metadata["packages"] if p["name"] == "gateway-application")
        for kind in [None, "build", "dev"]:
            application["dependencies"] = [{"name": "gateway-cgsl", "kind": kind,
                                            "path": "/repo/crates/gateway-cgsl"}]
            if kind == "dev":
                guard.check(self.metadata)
            else:
                with self.assertRaisesRegex(ValueError, "dev-only"):
                    guard.check(self.metadata)

    def test_process_and_semantic_frontend_remain_independent(self):
        # #191: aliases, platform conditions and test/build edges cannot bridge
        # the two languages or pull either implementation into the shared domain.
        for source, target in [("gateway-cgsl", "gateway-process"),
                               ("gateway-process", "gateway-cgsl"),
                               ("gateway-domain", "gateway-process"),
                               ("gateway-domain", "gateway-cgsl")]:
            for kind in [None, "dev", "build"]:
                for condition in [None, "cfg(windows)"]:
                    with self.subTest(source=source, target=target,
                                      kind=kind, condition=condition):
                        invalid = copy.deepcopy(self.metadata)
                        owner = next(p for p in invalid["packages"] if p["name"] == source)
                        owner["dependencies"].append({
                            "name": target, "rename": "semantic_contract",
                            "kind": kind, "target": condition,
                            "path": f"/repo/crates/{target}"})
                        with self.assertRaisesRegex(ValueError, "Forbidden dependency"):
                            guard.check(invalid)

    def test_outward_and_cross_component_dependencies(self):
        for source, target in [("gateway-domain", "gateway-application"),
                               ("gateway-application", "gateway-daemon"),
                               ("gateway-policy", "gateway-registry"),
                               ("gateway-context", "mcp")]:
            invalid = copy.deepcopy(self.metadata)
            next(p for p in invalid["packages"] if p["name"] == source)["dependencies"] = [{"name": target}]
            with self.assertRaises(ValueError):
                guard.check(invalid)

    def test_telemetry_dependencies_stay_outside_inner_crates(self):
        # The daemon implements the application port. No backend is needed by its callers.
        daemon = next(p for p in self.metadata["packages"] if p["name"] == "gateway-daemon")
        daemon["dependencies"].append({"name": "gateway-application", "path": "/repo/crates/gateway-application"})
        guard.check(self.metadata)
        self.assert_forbidden_in_inner_crates(["log", "tracing", "tracing-subscriber", "opentelemetry"])

    def test_codex_provider_and_mcp_dependencies_stay_outside_inner_crates(self):
        self.assert_forbidden_in_inner_crates([
            "codex", "codex-sdk", "async-openai", "openai", "rmcp", "mcp",
            "anthropic", "anthropic-sdk", "ollama-rs", "llama-cpp-2"])

    def assert_forbidden_in_inner_crates(self, dependencies):
        # Aliases and conditional/test/build edges must not hide a forbidden package.
        for package in self.metadata["packages"]:
            if package["name"] == "gateway-daemon":
                continue
            for provider in dependencies:
                for kind in [None, "dev", "build"]:
                    for target in [None, "cfg(windows)"]:
                        with self.subTest(crate=package["name"], provider=provider,
                                          kind=kind, target=target):
                            invalid = copy.deepcopy(self.metadata)
                            owner = next(p for p in invalid["packages"]
                                         if p["name"] == package["name"])
                            owner["dependencies"].append({
                                "name": provider, "rename": "serde", "kind": kind,
                                "target": target, "source": "registry+crates.io"})
                            with self.assertRaisesRegex(ValueError, "Forbidden dependency"):
                                guard.check(invalid)

    def test_unknown_member_and_substituted_core(self):
        self.metadata["packages"].pop()
        with self.assertRaises(ValueError):
            guard.check(self.metadata)
        self.setUp()
        application = next(p for p in self.metadata["packages"] if p["name"] == "gateway-application")
        application["dependencies"] = [{"name": "gateway-domain", "path": "/other/domain"}]
        with self.assertRaises(ValueError):
            guard.check(self.metadata)

    def test_external_source_substitution(self):
        for source in [{"path": "/tmp/serde"}, {"source": "git+https://example.test/serde"}]:
            self.metadata["packages"][0]["dependencies"] = [{"name": "serde", **source}]
            with self.assertRaises(ValueError):
                guard.check(self.metadata)
