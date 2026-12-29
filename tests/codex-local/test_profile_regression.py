"""Regression boundary for the ordinary profile's admission and source pins."""

import hashlib
import json
from pathlib import Path
import runpy
import unittest


ROOT = Path(__file__).resolve().parents[2]


class ProfileRegression(unittest.TestCase):
    def test_enrolled_profile(self):
        profile = runpy.run_path(str(ROOT / "scripts/install_codex_ordinary.py"))["profile"]
        model = dict(model_version="v1", artifact_digest="a" * 64, template_digest="b" * 64)
        for content in (b"original policy", b"revised policy"):
            digest = hashlib.sha256(content).hexdigest()
            reference = dict(id="rules", revision="r1", digest="sha256:" + digest)
            evidence = dict(reference=reference, source_id="policy", freshness="current",
                            sensitivity="NORMAL")
            mapping = dict(canonical_scope="project", revision="r1",
                           resources=[dict(reference=reference, provenance=[evidence])])
            admission = json.dumps({"mappings": [mapping]}, sort_keys=True).encode()
            result = profile(mapping, admission, model, now=1_800_000_000)
            capture = result["capture"]
            host = capture["binding"]["host_basis"]
            self.assertEqual(host["digest"], hashlib.sha256(admission).hexdigest())
            source, = capture["permitted_sources"]
            self.assertEqual(source["source"]["digest"], digest)
            alias, = capture["aliases"]
            self.assertEqual(alias["fact"]["source"], source["source"])
            target = json.loads(result["cgsl"])["target"]["reference"]
            self.assertEqual(target, source["source"])
