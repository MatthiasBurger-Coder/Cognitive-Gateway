"""Exercise the installed text/session path with a loopback proposal fixture."""
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
import subprocess
import threading
import unittest

import qualify_text
import test_qualification as existing


def digest(value):
    return 'sha256:' + hashlib.sha256(value.encode()).hexdigest()


PIN = dict(id='test-local', version='v1', artifact_digest=digest('artifact'),
           template_digest=digest('template'))
SUITE = json.loads((existing.ROOT / 'models/suites/natural-language-v1.json').read_text())


class Proposal(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path != '/v1/infer' or request['prompt'] != self.server.prompt:
            self.send_error(400)
            return
        self.server.calls += 1
        body = json.dumps(dict(
            schema_version='1.0', kind='proposal', model_id=PIN['id'],
            artifact_digest=PIN['artifact_digest'], metrics={},
            proposal=dict(action='inspect', target='payments', ambiguous=False),
            provenance=dict(model_version=PIN['version'], runtime='fixture', runtime_version='1',
                            runtime_configuration={}, prompt_version=SUITE['id'],
                            template_digest=PIN['template_digest'],
                            system_digest=digest(json.dumps(SUITE['system'], ensure_ascii=False)),
                            input_contract=SUITE['input_contract'], output_contract=SUITE['output_contract'])
        )).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class TextComponent(qualify_text.TextFixture, unittest.TestCase):
    def connect(self):
        env = {k: os.environ[k] for k in ('LLVM_PROFILE_FILE',) if k in os.environ}
        client = existing.Client(self.launch, environment=env, reply_timeout=35)
        self.addCleanup(client.close)
        self.assertIn('result', client.initialize())
        return client

    def test_registered_task_survives_restart_and_refuses_duplicate_start(self):
        text = 'Can you report the properties of payments?'
        self.register(text, model=False)
        with HTTPServer(('127.0.0.1', 0), Proposal) as server:
            server.prompt = text
            server.calls = 0
            self.mapping['natural_language']['model'] = dict(port=server.server_port, pin=PIN)
            self.save()
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                # A project hint must leave the registered command available
                # for the first explicit session start.
                hint = subprocess.run(
                    [str(existing.BIN / 'cg-prompt'), *self.launch,
                     '--operation', 'prompt.describe', '--request', '/dev/stdin'],
                    input=json.dumps(text), text=True, capture_output=True, timeout=35,
                    env={k: os.environ[k] for k in ('LLVM_PROFILE_FILE',) if k in os.environ})
                self.assertEqual(hint.returncode, 0, hint.stderr)
                result = json.loads(hint.stdout)['result']
                self.assertEqual(result['interpretation']['status'], 'validated', result)
                self.assertNotIn('session', result)
                self.assertEqual(server.calls, 1)
                client = self.connect()
                started = self.begin(client)
                self.assertEqual(client.close(), 0)
                client = self.connect()
                replay = self.submit(client)
                self.assertEqual([d['code'] for d in replay['diagnostics']], ['CG_DUPLICATE_COMMAND'])
                current = self.call(client, self.inspect(started))
                self.assertEqual(current['result'], started['result'])
                done = self.call(client, self.mutate('continue', current, 'compile'))
                self.assertEqual(done['status'], 'ok', done)
                self.assertEqual(done['result']['budget']['actions'], 1)
                self.assert_result(client, done['result']['session'], 'verified')
                self.assertEqual(server.calls, 3)
            finally:
                server.shutdown()
                worker.join()


if __name__ == '__main__':
    unittest.main()
