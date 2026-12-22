"""Contract examples only. Wire shape cannot authenticate a validator."""
import copy
import json
from pathlib import Path
import unittest

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / 'tests/fixtures/ordinary-prompt-v1'


def load(path):
    return json.loads(path.read_text(encoding='utf-8'))


class OrdinaryPromptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        schema = load(ROOT / 'schemas/ordinary-prompt.schema.json')
        task = load(ROOT / 'schemas/semantic-task.schema.json')
        Draft202012Validator.check_schema(schema)
        registry = Registry().with_resource(task['$id'], Resource.from_contents(task))
        cls.validator = Draft202012Validator(schema, registry=registry)
        cls.validated = load(FIXTURES / 'validated.json')

    def test_examples_and_exclusive_task_ownership(self):
        for status in ('validated', 'clarification', 'unsupported', 'rejected', 'unavailable'):
            with self.subTest(status=status):
                value = load(FIXTURES / f'{status}.json')
                self.validator.validate(value)
                outcome = value['outcome']
                self.assertEqual(status, outcome['status'])
                if status == 'validated':
                    self.assertEqual(value['binding']['task_digest'],
                                     (ROOT / 'tests/fixtures/semantic-task-v1/minimal.sha256')
                                     .read_text().strip())
                    continue
                self.assertEqual(set(outcome), {'status', 'reason'})
                for change in ({'task': self.validated['outcome']['task']},
                               {'task': None}, {'status': 'validated'}, {'reason': status}):
                    self.assertFalse(self.validator.is_valid(
                        dict(value, outcome=dict(outcome, **change))))
                self.assertFalse(self.validator.is_valid(dict(value, binding=self.validated['binding'])))

    def test_required_fields_and_closed_objects(self):
        for example in (self.validated, load(FIXTURES / 'clarification.json')):
            for key in (None, *[k for k in ('binding', 'outcome') if k in example]):
                fields = example if key is None else example[key]
                for field in [*fields, 'rewrite']:
                    with self.subTest(key=key, field=field):
                        value = copy.deepcopy(example)
                        obj = value if key is None else value[key]
                        if field in obj:
                            del obj[field]
                        else:
                            obj[field] = {'status': 'validated'}
                        self.assertFalse(self.validator.is_valid(value))

    def test_unknown_versions_and_forged_validation(self):
        for version in ('1.1', '2.0', 1):
            self.assertFalse(self.validator.is_valid(dict(self.validated, version=version)))
            value = copy.deepcopy(self.validated)
            value['outcome']['task']['schema_version'] = version
            self.assertFalse(self.validator.is_valid(value))
        outcome = self.validated['outcome']
        for task in (None, {'goal': 'Inspect', 'constraints': ''},
                     dict(outcome['task'], status='validated')):
            self.assertFalse(self.validator.is_valid(
                dict(self.validated, outcome=dict(outcome, task=task))))
        self.assertFalse(self.validator.is_valid({'version': '1.0', 'outcome': outcome}))
