#!/usr/bin/env python3
"""Exercise the packaged session entrypoints with a disposable PostgreSQL host."""
import argparse
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--image', required=True, help='local Gateway image reference')
    parser.add_argument('--output', type=Path, required=True, help='new evidence directory')
    args = parser.parse_args()
    postgres = os.environ.get('CG_COGNITIVE_TEST_CONTAINER')
    if not postgres or not os.environ.get('CG_COGNITIVE_TEST_DATABASE'):
        parser.error('run through cognitive-test-host.py for disposable PostgreSQL')
    docker = shutil.which('docker')
    if docker is None:
        parser.error('Docker is required')
    image = subprocess.check_output(
        [docker, 'image', 'inspect', '--format', '{{.Id}}', '--', args.image], text=True,
    ).strip()
    database_image = subprocess.check_output(
        [docker, 'container', 'inspect', '--format', '{{.Image}}', '--', postgres], text=True,
    ).strip()
    root = Path(__file__).resolve().parents[2]
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    (output / 'image-id.txt').write_text(image + '\n')
    (output / 'postgres-image-id.txt').write_text(database_image + '\n')

    with tempfile.TemporaryDirectory(prefix='cg-session-container-') as name:
        sandbox = Path(name).resolve()
        bin_dir = sandbox / 'bin'
        bin_dir.mkdir()
        for binary in ('cg', 'cg-local', 'cg-mcp'):
            path = bin_dir / binary
            command = [docker, 'run', '--rm', '--interactive', '--network', 'host',
                       '--user', f'{os.getuid()}:{os.getgid()}',
                       '--mount', f'type=bind,source={root},target={root},readonly',
                       '--mount', f'type=bind,source={sandbox},target={sandbox}',
                       '--entrypoint', f'/usr/local/bin/{binary}', image]
            path.write_text(f'#!/bin/sh\nexec {shlex.join(command)} "$@"\n')
            path.chmod(0o700)
        env = {**os.environ, 'TMPDIR': str(sandbox),
               'CG_QUALIFICATION_BIN_DIR': str(bin_dir), 'CG_SESSION_EVIDENCE_DIR': str(output)}
        command = [sys.executable, '-m', 'unittest', 'discover', '-s', str(root / 'tests/codex-local'),
                   '-p', 'test_sessions.py', '-v', '-k', 'test_baseline_cli_mcp_restart',
                   '-k', 'test_transport_health', '-k', 'test_backup_restore_and_version_checks']
        log_path = output / 'tests.log'
        with log_path.open('w') as log:
            run = subprocess.run(command, env=env, stdout=log, stderr=subprocess.STDOUT, check=False)
        sys.stdout.write(log_path.read_text())
        return run.returncode


if __name__ == '__main__':
    raise SystemExit(main())
