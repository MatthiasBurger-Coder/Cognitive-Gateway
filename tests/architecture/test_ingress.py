"""Keep the as-built graph in ADR-028 tied to the shipped entry points."""

import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
ADR = ROOT / "docs/adr/ADR-028-semantic-to-session.md"
DAEMON = ROOT / "crates/gateway-daemon/src"
APPLICATION = ROOT / "crates/gateway-application/src"


class ProductionIngress(unittest.TestCase):
    def test_graph_edges_have_production_evidence(self):
        diagram = (
            ADR.read_text(encoding="utf-8").split("```mermaid\n")[1].split("```")[0]
        )
        lines = diagram.splitlines()
        self.assertEqual(lines[0], "flowchart LR")
        edges = [re.sub(r"\[[^\]]+\]", "", line.strip()) for line in lines[1:]]
        mcp = DAEMON / "bin/cg-mcp.rs"
        cli = DAEMON / "bin/cg-local.rs"
        server = DAEMON / "local_mcp/mod.rs"
        app = DAEMON / "local_sessions.rs"
        sessions = APPLICATION / "sessions"
        coordinator = sessions / "coordinator.rs"
        evidence = {
            "MCP --> Admission": (mcp, "admit_local("),
            "Invoke --> Admission": (DAEMON / "bin/cg-invoke.rs", "local::launch("),
            "App --> Text": (app, "profile.submit("),
            "Text --> Validator": (
                DAEMON / "natural_language/transport.rs",
                ".submit_text(&capture, req.input, at, None)",
            ),
            "CLI --> Admission": (DAEMON / "bin/shared/local.rs", "admit_local("),
            "Admission --> App": (
                DAEMON / "codex_workspace.rs",
                "LocalApplication::new(",
            ),
            "MCP --> Server": (mcp, ".serve(&mut transport"),
            "Server --> Call": (server, '"tools/call" => self.call('),
            "Call --> App": (server, "self.application.execute_with_context("),
            "CLI --> App": (cli, "facade.execute_with_context("),
            "App --> Bridge": (app, "self.start_artifact("),
            "Bridge --> Project": (DAEMON / "local_sessions/semantic_artifact.rs", "mapping.project("),
            "Bridge --> Coordinator": (DAEMON / "local_sessions/semantic_artifact.rs", "coordinator.execute(&owner, command)"),
            "App --> Facade": (app, "self.facade.execute("),
            "App --> Decode": (app, "boundary::decode("),
            "App --> Coordinator": (app, "coordinator.execute(&owner, command)"),
            "Coordinator --> Register": (coordinator, "self.host.register_goal("),
            "Coordinator --> Semantic": (coordinator, "self.start_semantics("),
            "Semantic --> Evaluate": (
                sessions / "semantic_session.rs",
                "runtime.evaluate(",
            ),
            "Evaluate --> Validator": (
                DAEMON / "local_sessions/semantics.rs",
                "CompletenessValidator {",
            ),
            "Invoke --> Host": (DAEMON / "bin/cg-invoke.rs", "?.execute(operation)"),
            "CG --> Declarative": (DAEMON / "bin/cg.rs", "declarative_cli::run("),
            "Daemon --> Bootstrap": (
                DAEMON / "main.rs",
                'println!("Cognitive Gateway bootstrap")',
            ),
        }
        self.assertCountEqual(edges, evidence.keys())
        for edge, (path, call) in evidence.items():
            with self.subTest(edge=edge):
                source = path.read_text(encoding="utf-8")
                self.assertIn("".join(call.split()), "".join(source.split()))

    def test_structured_start_registration(self):
        catalog = json.loads(
            (ROOT / "schemas/codex/v2/catalog.json").read_text(encoding="utf-8")
        )
        names = [
            tool["name"]
            for tool in catalog["tools"]
            if tool["operation"] == "session.start"
        ]
        self.assertEqual(names, ["cg_session_start_v2"])
        server = (DAEMON / "local_mcp/mod.rs").read_text(encoding="utf-8")
        for marker, registration in [
            ('"tools/list"', "boundary::tools()"),
            ("fn call(", 'boundary::artifact("catalog")'),
        ]:
            section = server.split(marker, 1)[1]
            self.assertLess(
                section.index("if self.application.session_v2_enabled()"),
                section.index(registration),
            )

    def test_local_evidence_links_resolve(self):
        for link in re.findall(r"\]\((\.\.?/[^)]+)\)", ADR.read_text(encoding="utf-8")):
            self.assertTrue((ADR.parent / link).is_file(), link)
