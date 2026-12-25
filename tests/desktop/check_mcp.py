"""Exercise the actual desktop admissions over stdio in disposable verifier containers."""
import json
import os
from pathlib import Path
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / folder) for folder in
                ("operations/desktop", "scripts", "tests/codex-local")]
import entry
import test_qualification as qualification


def check(role):
    os.umask(0o077)
    entry.require(role in ("codex", "pi"))
    entry.install(role)
    if role == "pi":
        server = json.loads((entry.HOME / ".pi/agent/mcp.json").read_text())["mcpServers"]["cognitive_gateway"]
        enabled = set(server["toolExposure"])
    else:
        server = tomllib.loads((ROOT / ".codex/config.toml").read_text())["mcp_servers"]["cognitive_gateway"]
        enabled = set(server["enabled_tools"])
    mapping, = json.loads(entry.ADMISSION.read_text())["mappings"]
    refs = {r["reference"]["id"]: r["reference"] for r in mapping["resources"]}
    launch = server["args"][2:]
    options = dict(zip(launch[::2], launch[1::2], strict=True))
    qualification.BIN = Path("/usr/local/bin")
    client = qualification.Client(launch)
    called = set()

    def invoke(operation, inputs, *, foreign=False):
        scope = mapping["scope"].copy()
        if foreign:
            other = "pi" if role == "codex" else "codex"
            scope["binding_id"] = other + "-" + scope["workspace_id"]
        response = client.call(dict(
            schema_version="1.0", operation=operation, scope=scope, input=inputs,
            execution=dict(operating_mode="DEVELOPMENT", execution_profile="FULL_PATH"),
            correlation=dict(request_id="desktop-probe")))
        if foreign:
            entry.require(response["diagnostics"][0]["code"] == "CG_SCOPE_DENIED")
        else:
            entry.require(response["status"] == "ok" and response["scope"] == scope)
            called.add("cg_" + operation.replace(".", "_") + "_v1")
        return response

    try:
        hello = client.exchange("initialize", {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": options["--client-name"], "version": options["--client-version"]}})
        entry.require("result" in hello)
        client.exchange("notifications/initialized", notify=True)
        for key in ("cg-project-cargo-workspace", "cg-project-cgsl-dev-edge"):
            invoke("situation.inspect", {"situation": {"kind": "reference", "reference": refs[key]}})
        invoke("situation.assess", {"situation": {"kind": "reference", "reference": refs["assembly"]}})
        pins = {k: refs[k] for k in ("plan", "rules", "process")}
        resolved = invoke("capabilities.resolve", pins)
        resolution, = [p["reference"] for p in resolved["provenance"]
                       if p["reference"]["id"] == "local-resolution"]
        invoke("state.explain", {"resolution": resolution})
        invoke("context.compile", dict(resolution=resolution, projection=refs["projection"],
                                       candidates=[], step_id="step-condition.0"))
        invoke("capabilities.resolve", pins, foreign=True)
        entry.require(called == enabled == set(entry.desktop_tools()))
    finally:
        entry.require(client.close() == 0)


if __name__ == "__main__":
    check(sys.argv[1])
