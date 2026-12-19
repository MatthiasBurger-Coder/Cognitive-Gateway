#!/usr/bin/env python3
"""Keep EPIC-08 closure bound to an operator-retained live system report."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re


REQUIRED = {f'279-{number:02}' for number in range(1, 15)}


def validate(report, revision, directory):
    if report.get('schema_version') != 1 or report.get('issue') != 271:
        raise ValueError('Unsupported EPIC-08 closure evidence')
    if report.get('revision') != revision or not re.fullmatch(r'[0-9a-f]{40}', revision):
        raise ValueError('EPIC-08 evidence revision differs from the release candidate')
    if report.get('source_dirty') is not False or report.get('release_status') != 'COMPLETE':
        raise ValueError('A clean, fully qualified release candidate is required')
    live = report['live_system']
    if (live.get('status'), live.get('evidence_kind'), live.get('level')) != ('PASS', 'LIVE', 'SYSTEM'):
        raise ValueError('Combined live system qualification is required')
    for key in ('run_id', 'installed_client', 'provider_profile', 'target', 'operator_approval'):
        if not isinstance(live.get(key), str) or not live[key].strip():
            raise ValueError(f'Missing live system binding: {key}')
    identities = ('client_binary_sha256', 'cg_local_sha256', 'cg_mcp_sha256', 'provider_profile_sha256')
    if not all(re.fullmatch(r'[0-9a-f]{64}', live.get(key, '')) for key in identities):
        raise ValueError('Missing live client, gateway or provider profile digests')
    criteria = report['criteria']
    artifacts = report['artifact_sha256']
    if set(criteria) != REQUIRED or not isinstance(artifacts, dict) or not artifacts:
        raise ValueError('Incomplete EPIC-08 acceptance criteria or artifacts')
    references = {live['receipt'], report['quality_summary']}
    for name, result in criteria.items():
        if (result.get('status') != 'PASS' or not isinstance(result.get('artifacts'), list)
                or not result['artifacts']):
            raise ValueError(f'Criterion has no passing evidence: {name}')
        references.update(result['artifacts'])
    if not references.issubset(artifacts):
        raise ValueError('Referenced EPIC-08 artifacts lack digests')
    for name, digest in artifacts.items():
        path = (directory / name).resolve()
        if not path.is_relative_to(directory) or not path.is_file():
            raise ValueError(f'Missing or out-of-bundle artifact: {name}')
        with path.open('rb') as source:
            if hashlib.file_digest(source, 'sha256').hexdigest() != digest:
                raise ValueError(f'Artifact digest mismatch: {name}')

    receipt = json.loads((directory / live['receipt']).read_text(encoding='utf-8'))
    if any(receipt.get(key) != live[key] for key in identities + (
            'run_id', 'installed_client', 'provider_profile', 'target', 'operator_approval'
    )) or receipt.get('revision') != revision:
        raise ValueError('Live receipt does not identify this run and candidate')
    intake, effect, reuse = (receipt[key] for key in ('intake', 'effect', 'reuse'))
    if not intake.get('source_revision') or intake.get('authenticated') is not True \
            or intake.get('clarification_revalidated') is not True:
        raise ValueError('Missing authenticated issue intake and revision-bound clarification')
    if (not effect.get('dispatch') or not effect.get('provider_change') or not effect.get('consent')
            or not effect.get('readback_request') or effect['readback_request'] == effect['dispatch']
            or effect.get('readback_change') != effect['provider_change']
            or effect.get('verified_goal') is not True):
        raise ValueError('Missing independent causal readback and verified goal')
    procedure = reuse.get('procedure')
    if (not reuse.get('followup_run') or reuse['followup_run'] == live['run_id']
            or not reuse.get('verified_experience') or not reuse.get('approval')
            or not isinstance(procedure, dict) or not procedure.get('id')
            or type(procedure.get('version')) is not int or procedure['version'] < 1
            or not re.fullmatch(r'[0-9a-f]{64}', procedure.get('digest', ''))
            or reuse.get('executed_procedure') != procedure):
        raise ValueError('Missing approved procedure reuse in a subsequent run')

    quality = json.loads((directory / report['quality_summary']).read_text(encoding='utf-8'))
    manifest_path = Path(__file__).with_name('quality-gates.json')
    manifest = json.loads(manifest_path.read_text(encoding='utf-8'))
    if (quality.get('revision') != revision or quality.get('status') != 'PASS'
            or quality.get('worktree_status') != ''
            or [{key: gate[key] for key in ('name', 'command')} for gate in quality['gates']] != manifest
            or any(gate.get('status') != 'PASS' or type(gate.get('exit_code')) is not int
                   or gate['exit_code'] != 0 for gate in quality['gates'])):
        raise ValueError('The full quality manifest must pass on the same clean candidate')


def claims(event):
    spec = importlib.util.spec_from_file_location('epic04', Path(__file__).with_name('qualify-epic04.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    pr = event['pull_request']
    return module.closure_claims((pr.get('title') or '') + '\n' + (pr.get('body') or ''), (271, 279))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--report', type=Path)
    parser.add_argument('--pr-event', type=Path)
    args = parser.parse_args()
    try:
        if args.pr_event and not claims(json.loads(args.pr_event.read_text(encoding='utf-8'))):
            return 0
        if args.report is None:
            raise ValueError('EPIC-08 closure requires a separately retained LIVE system bundle')
        report = args.report.resolve()
        validate(json.loads(report.read_text(encoding='utf-8')), args.revision, report.parent)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        parser.exit(1, f'EPIC-08 NOT_COMPLETE: {error}\n')
    print('EPIC-08 closure evidence is bound to the release candidate')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
