"""Audit contributor guidance against the checked-out resolver and hook."""

import importlib.util
import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
POLICY = "docs/engineering/project-lifecycle.md"
SKILLS = [
    f".agents/skills/{name}/SKILL.md"
    for name in (
        "github-sub-issues",
        "hardening-workflow",
        "rca-three-amigos-resolution",
        "root-cause-analysis",
        "three-amigos-requirement-gatekeeper",
    )
]
spec = importlib.util.spec_from_file_location("gateway_hook", ROOT / "scripts/codex_gateway_hook.py")
hook = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hook)


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def audit_examples(path, source):
    routes = json.loads(read(".agents/capabilities/routes.json"))
    known = routes["routes"].keys() | routes["skills"].keys()
    for number, line in enumerate(source.splitlines(), 1):
        for example in [line.strip(), *re.findall(r"`([^`]+)`", line)]:
            match = hook.TRIGGER.match(example)
            if match and example[match.end():].strip():
                if example != line.strip():
                    yield f"{path}:{number} isolate inspection examples on their own line"
                try:
                    hook.parse_task(example[match.end():].strip())
                except hook.Blocked as exc:
                    yield f"{path}:{number} {exc}"
            if example.startswith("python3 -B .agents/capabilities/resolver.py "):
                # Contributor entries only select routes. Pin and activation
                # commands belong in the separate resolver operator guide.
                for arg in example.split()[3:]:
                    if arg not in known and arg not in {"<skill-name>", "--read-only", "--offline"}:
                        yield f"{path}:{number} unsupported selection argument {arg}"


class LifecycleTests(unittest.TestCase):
    def test_profile_and_routes(self):
        policy = read(POLICY)
        revision = json.loads(read(".agents/capabilities/lock.json"))["revision"]
        self.assertIn(f"`{revision}`", policy)
        self.assertIn(f"/tree/{revision}/", policy)
        for skill in SKILLS:
            self.assertIn(f"](../../{skill})", policy)
        for path in [POLICY, "AGENTS.md", ".agents/AGENTS.md", "docs/README.md",
                     "README.md", "docs/engineering/advisory-receipts.md", *SKILLS]:
            with self.subTest(path=path):
                self.assertEqual(list(audit_examples(path, read(path))), [])

    def test_examples_reject_edits_and_invented_routes(self):
        bad = "CG: Ändere das README\npython3 -B .agents/capabilities/resolver.py auto-merge"
        bad += "\nRun `CG: Abhängigkeiten` then edit README."
        bad += "\npython3 -B .agents/capabilities/resolver.py intake --auto-merge"
        errors = list(audit_examples("guide.md", bad))
        self.assertEqual([error.split()[0] for error in errors], [f"guide.md:{n}" for n in range(1, 5)])

    def test_inspection_triggers_and_documented_requests(self):
        root = read("AGENTS.md").split("For ordinary prompts")[0]
        for trigger in ["CG:", "Cognitive Gateway:", "Nutze Cognitive Gateway",
                        "Verwende Cognitive Gateway", "Use Cognitive Gateway"]:
            self.assertIn(f"`{trigger}`", root)
            self.assertTrue(hook.TRIGGER.match(trigger))
        # The hook guide also has an explicitly rejected inline counterexample.
        examples = [line for line in read("docs/codex-gateway-hook.md").splitlines()
                    if hook.TRIGGER.match(line)]
        self.assertTrue(examples)
        for number, line in enumerate(read("docs/codex-gateway-hook.md").splitlines(), 1):
            if hook.TRIGGER.match(line):
                with self.subTest(line=number):
                    self.assertEqual(list(audit_examples("hook", line)), [])

    def test_local_references(self):
        for path in [POLICY, "docs/engineering/advisory-receipts.md",
                     "AGENTS.md", ".agents/AGENTS.md", "docs/engineering/qualification.md",
                     "docs/declarative-quality-gates.md", "docs/codex-gateway-hook.md",
                     "docs/README.md", "README.md", "docs/three-amigos-skill-validation.md",
                     ".agents/skills/three-amigos-requirement-gatekeeper/references/repository-checks.md",
                     ".agents/skills/rca-three-amigos-resolution/references/resolution-record.md",
                     *SKILLS]:
            for link in re.findall(r"\]\(([^)]+)\)", read(path)):
                if "://" in link:
                    continue
                target, _, anchor = link.partition("#")
                file = (ROOT / path).parent / target if target else ROOT / path
                with self.subTest(path=path, link=link):
                    self.assertTrue(file.exists())
                    if anchor:
                        headings = re.findall(r"^#+ (.+)$", read(file), re.M)
                        self.assertIn(anchor, [re.sub(r"[^\w -]", "", h.lower()).replace(" ", "-")
                                               for h in headings])
