"""Exercise the actual HTTP service with temporary state and loopback transports."""
import contextlib
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'services/local-model'))
import ingress
import service

TOKEN = 'a' * 64
AUTH = {'Authorization': 'Bearer ' + TOKEN}


@contextlib.contextmanager
def serving(server):
    thread = threading.Thread(target=server.serve_forever, args=(.02,))
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


class IngressTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.secret = root / 'secret'
        self.secret.write_text(TOKEN + '\n')
        self.secret.chmod(0o600)
        self.enterContext(patch.dict(os.environ, CG_MODEL_TOKEN_FILE=str(self.secret),
                                     CG_MODEL_REGISTRY=str(root / 'registry.json'),
                                     CG_MODEL_TIMEOUT='3', CG_MODEL_ROUTES='infer,invoke',
                                     CG_MODEL_REQUESTS_PER_MINUTE='60',
                                     CG_MODEL_CONCURRENCY='1', CG_MODEL_QUEUE='0'))
        self.server = self.enterContext(serving(ingress.Server(('127.0.0.1', 0), service.Handler)))

    def send(self, path='/v1/infer', data=b'{"role":"test"}', headers=AUTH):
        client = http.client.HTTPConnection(*self.server.server_address, timeout=4)
        self.addCleanup(client.close)
        client.request('GET' if data is None else 'POST', path, data, headers)
        return client

    def read(self, client):
        with client.getresponse() as response:
            return response.status, json.loads(response.read())

    def status(self, *args, **kwargs):
        return self.read(self.send(*args, **kwargs))[0]

    def test_bind(self):
        with patch.object(service, 'Registry') as registry:
            for path in ('/v1/infer', '/v1/invoke'):
                for headers in ({}, {'Authorization': 'Bearer wrong'}):
                    self.assertEqual(self.status(path, b'bad', headers), 401)
                self.assertEqual(self.status(path, headers={**AUTH, 'Transfer-Encoding': 'chunked'}), 400)
            self.server.routes = {'infer'}
            self.assertEqual(self.status('/v1/invoke'), 403)
            registry.assert_not_called()
        with patch.object(service.Registry, 'infer', return_value={'ok': True}):
            self.assertEqual(self.read(self.send()), (200, {'ok': True}))
        with patch.object(ingress, 'Server') as server, patch('sys.argv', ['service', 'serve']):
            for value, host in [('0', '127.0.0.1'), ('1', '0.0.0.0')]:
                with patch.dict(os.environ, CG_MODEL_PRIVATE_NETWORK=value):
                    service.main()
                    self.assertEqual(server.call_args.args[0], (host, 8091))
            with patch.dict(os.environ, CG_MODEL_PRIVATE_NETWORK='1', CG_MODEL_ORDINARY_LOOPBACK='1'), \
                    patch.object(service, 'schedule_preload') as schedule:
                service.main()
                schedule.assert_called_once()
                self.assertEqual(server.call_args.args[0], ('127.0.0.1', 18093))

    def test_config(self):
        for key, value in [('CONCURRENCY', '0'), ('QUEUE', '-1'), ('ROUTES', 'other'),
                           ('TOKEN_FILE', ''), ('TIMEOUT', '0')]:
            with patch.dict(os.environ, {'CG_MODEL_' + key: value}), self.assertRaises(ValueError):
                ingress.Server(('127.0.0.1', 0), service.Handler)
        link = self.secret.with_name('link')
        link.symlink_to(self.secret)
        with patch.dict(os.environ, CG_MODEL_TOKEN_FILE=str(link)), self.assertRaises(OSError):
            ingress.credential()
        self.secret.chmod(0o644)
        with self.assertRaises(ValueError):
            ingress.credential()
        self.secret.chmod(0o600)
        self.secret.write_text('broken')
        with self.assertRaises(ValueError):
            ingress.credential()

    def test_threads(self):
        entered, resume = threading.Event(), threading.Event()

        def wait(request):
            entered.set()
            resume.wait(2)
            return {'ok': True}

        with patch.object(service.Registry, 'infer', side_effect=wait):
            first = self.send()
            self.assertTrue(entered.wait(1))
            try:
                self.assertEqual(self.status(), 429)
                self.assertEqual(self.status('/health', None), 200)
                self.server.capacity.queue = 1
                queued = self.send()
                self.until(lambda: self.server.capacity.waiting == 1)
                self.assertEqual(self.status(), 429)
                queued.close()
                self.until(lambda: self.server.capacity.waiting == 0)
            finally:
                resume.set()
            self.assertEqual(self.read(first)[0], 200)
            self.server.capacity.available = 0
            self.assertEqual(self.status(), 429)

    def until(self, condition):
        until = time.monotonic() + 1
        while not condition():
            self.assertLess(time.monotonic(), until)
            time.sleep(.005)

    def test_desktop_residency(self):
        profile = dict(runtime_model='snapshot', artifact_digest='sha256:abc', context_limit=4096)
        model = dict(name='snapshot', digest='abc', expires_at='2099-01-01T00:00:00Z')
        suite = dict(output_schema={}, system='system')
        with patch.dict(os.environ, CG_MODEL_ORDINARY_LOOPBACK='1'), \
                patch.object(service.Registry, 'active', return_value=profile), \
                patch.object(service, 'load', return_value=suite), \
                patch.object(service.Runtime, 'generate', return_value={}) as generate, \
                patch.object(service.Runtime, 'call') as call, \
                patch.object(service, 'schedule_preload') as schedule:
            for data in ({}, {'models': []}, {'models': [dict(model, digest='other')]},
                         {'models': [dict(model, name='other')]},
                         {'models': [dict(model, expires_at='bad')]},
                         {'models': [dict(model, expires_at='2020-01-01T00:00:00Z')]}):
                call.return_value = data
                self.assertEqual(self.status(data=b'{"role":"test","output_schema":{}}'), 503)
                self.assertEqual(self.status('/ready', None), 503)
            generate.assert_not_called()
            self.until(lambda: schedule.called)
            call.return_value = {'models': [model]}
            self.assertEqual(self.status('/ready', None), 200)
            self.assertEqual(self.status(data=b'{"role":"test","output_schema":{}}'), 200)
            generate.assert_called_once()

    def test_preload_skips_changed_registry(self):
        def change_during_check(role):
            # A writer must be able to acquire the lock during runtime checks.
            with service.Registry().locked() as writer:
                writer.state['aliases'][role] = 'replacement'
                writer.save('promote', 'replacement')
            return {'runtime_model': 'old', 'context_limit': 4096}

        with patch.object(service.Registry, 'active', side_effect=change_during_check) as active, \
                patch.object(service.Runtime, 'resident', return_value=False) as resident, \
                patch.object(service.Runtime, 'call') as call:
            service.schedule_preload(self.server)
            self.until(lambda: not self.server.preload_lock.locked())
            active.assert_called_once()
            resident.assert_called_once()
            call.assert_not_called()
            self.assertEqual(self.server.capacity.quarantined, 0)

    def test_desktop_preload(self):
        entered, resume = threading.Event(), threading.Event()

        class Provider(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b'{"models":[]}')

            def do_POST(self):
                self.server.payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
                entered.set()
                resume.wait(2)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b'{"done":false}')

        profile = dict(runtime_model='snapshot', artifact_digest='sha256:abc', context_limit=4096)
        with serving(ThreadingHTTPServer(('127.0.0.1', 0), Provider)) as upstream, \
                patch.dict(os.environ, CG_MODEL_RUNTIME_ENDPOINT=f'http://127.0.0.1:{upstream.server_port}'), \
                patch.object(service.Registry, 'active', return_value=profile):
            service.schedule_preload(self.server)
            try:
                self.assertTrue(entered.wait(1))
                self.assertEqual(self.server.capacity.active, 1)
                self.assertNotIn('prompt', upstream.payload)
                self.assertEqual(upstream.payload['options']['num_ctx'], 4096)
                service.schedule_preload(self.server)
                self.assertEqual(self.server.capacity.available, 59)
            finally:
                resume.set()
            self.until(lambda: self.server.capacity.quarantined == 1)
            self.assertEqual(ingress.Capacity().quarantined, 1)
            self.assertEqual(self.status('/ready', None), 503)

    def test_pre_dispatch_bound(self):
        sockets = [socket.create_connection(self.server.server_address, timeout=2) for _ in range(4)]
        try:
            self.assertIn(b'429', sockets[-1].recv(128))
            self.assertEqual(self.server.capacity.active, 0)
            self.assertEqual(self.status('/health', None), 200)
        finally:
            for sock in sockets:
                sock.close()

    def test_lock(self):
        entered, resume = threading.Event(), threading.Event()

        def wait(request):
            entered.set()
            resume.wait(2)
            return {'stale': True}

        with service.Registry().locked() as r:
            for name in ('old', 'replacement'):
                profile = dict(model_id=name, role='test', lifecycle='candidate')
                r.state['profiles'][name] = {'profile': profile}
            with patch.object(r, 'qualified'):
                r.promote('old')
        with patch.object(service.Registry, 'infer', side_effect=wait), \
                patch.object(service.Registry, 'qualified'), patch.dict(os.environ, CG_MODEL_ROLE='test'):
            client = self.send()
            self.assertTrue(entered.wait(1))
            try:
                self.assertEqual(self.status('/ready', None), 200)
                with service.Registry().locked() as r:
                    r.promote('replacement')
                    r.rollback('test')
                    r.disable('replacement')
                    self.assertEqual(r.state['aliases']['test'], 'old')
                    self.assertEqual(r.profile('replacement')['lifecycle'], 'disabled')
            finally:
                resume.set()
            status, data = self.read(client)
            self.assertEqual((status, data['error']), (503, 'registry_changed'))
            self.assertNotIn('stale', data)

    def test_status(self):
        self.assertEqual(self.status(data=b'null'), 400)
        self.assertEqual(self.status(data=b'{}'), 400)
        self.assertEqual(self.status('/v1/invoke', b'{}'), 400)
        self.assertEqual(self.status('/wrong'), 404)
        self.assertEqual(self.status(data=b''), 413)
        with patch.object(service.Registry, 'locked', side_effect=OSError('private-path')):
            status, body = self.read(self.send())
            self.assertEqual(status, 503)
            self.assertNotIn('private-path', str(body))
        with service.Registry().locked():
            self.assertEqual(self.read(self.send())[1]['error'], 'registry_busy')

    def test_disconnect_and_deadline(self):
        for disconnect in (True, False):
            started, stopped = threading.Event(), threading.Event()

            class Slow(BaseHTTPRequestHandler):
                def do_POST(self):
                    self.rfile.read(int(self.headers['Content-Length']))
                    started.set()
                    self.connection.settimeout(3)
                    if self.connection.recv(1) == b'':
                        stopped.set()

            def generate(registry, request):
                return registry.runtime.call('/api/generate', {})

            with serving(ThreadingHTTPServer(('127.0.0.1', 0), Slow)) as upstream, \
                    patch.dict(os.environ, CG_MODEL_RUNTIME_ENDPOINT=f'http://127.0.0.1:{upstream.server_port}'), \
                    patch.object(service.Registry, 'infer', generate):
                # The previous fake-runtime instance has been shut down.
                for marker in ingress.marker_dir().glob('job-*'):
                    marker.unlink()
                self.server.capacity = ingress.Capacity()
                self.server.timeout_seconds = .3
                client = self.send()
                self.assertTrue(started.wait(1))
                if disconnect:
                    client.close()
                else:
                    self.assertEqual(self.read(client)[0], 504)
                self.assertTrue(stopped.wait(1))
                self.until(lambda: self.server.capacity.quarantined == 1)
                self.assertEqual(ingress.Capacity().quarantined, 1)
                self.assertEqual(self.status(), 503)
                self.assertEqual(self.status('/ready', None), 503)
                self.assertEqual(self.status('/health', None), 200)


    def test_upstream_response_boundaries(self):
        class Provider(BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers['Content-Length']))
                self.send_response(self.server.code)
                self.send_header('Content-Length', str(len(self.server.data)))
                self.end_headers()
                self.wfile.write(self.server.data)

        def generate(registry, request):
            return registry.runtime.call('/api/generate', {})

        with serving(ThreadingHTTPServer(('127.0.0.1', 0), Provider)) as upstream, \
                patch.dict(os.environ, CG_MODEL_RUNTIME_ENDPOINT=f'http://127.0.0.1:{upstream.server_port}'), \
                patch.object(service.Registry, 'infer', generate):
            for code, data in [(200, b'{"done":true}'), (200, b'bad'), (200, b'{}'),
                               (200, b' ' * (service.MAX_BYTES + 1)), (502, b'private detail')]:
                upstream.code, upstream.data = code, data
                for file in ingress.marker_dir().glob('job-*'):
                    file.unlink()
                self.server.capacity = ingress.Capacity()
                status, result = self.read(self.send())
                self.assertEqual(status, 200 if data == b'{"done":true}' else 503)
                self.assertNotIn('private detail', str(result))
                self.assertEqual(self.server.capacity.quarantined, int(status != 200))
        with patch.dict(os.environ, CG_MODEL_RUNTIME_ENDPOINT='file:///invalid'), \
                patch.object(service.Registry, 'infer', generate):
            for file in ingress.marker_dir().glob('job-*'):
                file.unlink()
            self.server.capacity = ingress.Capacity()
            self.assertEqual(self.status(), 503)

    def test_marker_error_and_stalled_connect(self):
        with patch.object(ingress.os, 'scandir', side_effect=PermissionError()):
            with self.assertRaises(PermissionError):
                ingress.Capacity()
        stalled = threading.Event()
        original = http.client.HTTPConnection.connect
        self.server.timeout_seconds = .15
        try:
            with patch.object(http.client.HTTPConnection, 'connect', autospec=True,
                              side_effect=lambda c: stalled.wait(2) if c.port == 11434 else original(c)), \
                    patch.object(service.Registry, 'infer', lambda r, _: r.runtime.call('/api/version')), \
                    patch.dict(os.environ, CG_MODEL_RUNTIME_ENDPOINT='http://127.0.0.1:11434'):
                self.assertEqual(self.status(), 504)
                self.assertEqual(self.server.capacity.quarantined, 0)
        finally:
            stalled.set()

    def test_response_write_is_unlocked_and_never_reclassified(self):
        entered, resume = threading.Event(), threading.Event()
        calls = []

        import socketserver

        def broken(writer, data):
            calls.append(data.split(b' ')[1])
            entered.set()
            resume.wait(2)
            raise BrokenPipeError()

        with patch.object(service.Registry, 'infer', return_value={'ok': True}), \
                patch.object(socketserver._SocketWriter, 'write', broken):
            client = self.send()
            self.assertTrue(entered.wait(1))
            try:
                start = time.monotonic()
                with service.Registry().locked() as r:
                    r.save('concurrent', 'profile')
                self.assertLess(time.monotonic() - start, 1)
            finally:
                resume.set()
            with self.assertRaises(http.client.RemoteDisconnected):
                client.getresponse()
            self.assertEqual(calls, [b'200'])
