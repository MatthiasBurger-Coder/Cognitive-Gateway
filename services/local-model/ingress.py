"""Bounded ingress for the optional model service. No application authority."""
import concurrent.futures
import contextlib
import hmac
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import select
import socket
import stat
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit


class Failure(Exception):
    def __init__(self, status, code):
        self.status, self.code = status, code


def setting(name, default, ceiling, minimum=1):
    value = int(os.environ.get('CG_MODEL_' + name, default))
    if not minimum <= value <= ceiling:
        raise ValueError('invalid model service limit')
    return value


def credential():
    path = Path(os.environ.get('CG_MODEL_TOKEN_FILE', ''))
    if not path.is_absolute() or '..' in path.parts:
        raise ValueError('private model credential required')
    with contextlib.ExitStack() as stack:
        parent = None
        for part in path.parts:
            flags = os.O_NOFOLLOW | os.O_NONBLOCK | os.O_RDONLY
            fd = os.open(part, flags, dir_fd=parent)
            stack.callback(os.close, fd)
            info = os.fstat(fd)
            if info.st_uid not in (0, os.geteuid()):
                raise ValueError('invalid credential owner')
            if stat.S_ISDIR(info.st_mode):
                if info.st_mode & 0o022 and not (info.st_uid == 0 and info.st_mode & stat.S_ISVTX):
                    raise ValueError('untrusted credential directory')
            parent = fd
        if not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) not in (0o400, 0o600):
            raise ValueError('invalid credential permissions')
        raw = os.read(fd, 67)
    if not re.fullmatch(rb'[a-f0-9]{64}\n?', raw):
        raise ValueError('invalid model credential')
    return b'Bearer ' + raw.rstrip(b'\n')


def marker_dir():
    default = Path.home() / '.local/state/cognitive-gateway/models.json'
    path = Path(os.environ.get('CG_MODEL_REGISTRY', default))
    return path.with_name(path.name + '.inflight')


def sync_directory(path):
    fd = os.open(path, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


class Capacity:
    """At most N executing, Q waiting. Quarantined permits cannot be reused."""
    def __init__(self):
        self.limit = setting('CONCURRENCY', 1, 64)
        self.queue = setting('QUEUE', 0, 128, 0)
        self.rate = setting('REQUESTS_PER_MINUTE', 60, 60000)
        self.available = self.rate
        self.last = time.monotonic()
        self.condition = threading.Condition()
        self.active = self.waiting = 0
        # A previous process may have died before observing completion.
        directory = marker_dir()
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        sync_directory(directory.parent)
        # Path.glob can suppress enumeration errors. Refuse an unreadable
        # directory instead of treating its unobserved permits as available.
        with os.scandir(directory) as entries:
            self.quarantined = min(self.limit, sum(e.name.startswith('job-') for e in entries))

    @contextlib.contextmanager
    def permit(self, guard):
        with self.condition:
            now = time.monotonic()
            self.available = min(self.rate, self.available + (now - self.last) * self.rate / 60)
            self.last = now
            if self.available < 1:
                raise Failure(429, 'rate_limited')
            self.available -= 1
            if self.quarantined == self.limit:
                raise Failure(503, 'runtime_quarantined')
            if self.active + self.quarantined >= self.limit and self.waiting >= self.queue:
                raise Failure(429, 'busy')
            self.waiting += 1
            try:
                while self.active + self.quarantined >= self.limit:
                    if self.quarantined == self.limit:
                        raise Failure(503, 'runtime_quarantined')
                    guard.check()
                    self.condition.wait(0.05)
                guard.check()
                self.active += 1
            finally:
                self.waiting -= 1
        try:
            yield
        finally:
            with self.condition:
                self.active -= 1
                if guard.uncertain:
                    self.quarantined += 1
                    print('model capacity quarantined', file=sys.stderr, flush=True)
                self.condition.notify_all()


class Server(ThreadingHTTPServer):
    # Reserve two handler slots beyond the inference + waiter budget for probes.
    def __init__(self, address, handler):
        self.authorization = credential()
        self.capacity = Capacity()
        self.preload_lock = threading.Lock()
        self.handlers = threading.BoundedSemaphore(self.capacity.limit + self.capacity.queue + 2)
        self.probes = threading.BoundedSemaphore(2)
        self.reserved = set()
        self.reserve_lock = threading.Lock()
        self.timeout_seconds = setting('TIMEOUT', 180, 3600)
        self.routes = frozenset(os.environ.get('CG_MODEL_ROUTES', 'infer,invoke').split(','))
        if not self.routes or not self.routes <= {'infer', 'invoke'}:
            raise ValueError('invalid model routes')
        super().__init__(address, handler)

    def process_request(self, request, address):
        if not self.handlers.acquire(blocking=False):
            # Only complete probe headers may borrow the reserve. Never start
            # extra threads just to classify slow or incomplete connections.
            request.settimeout(0.05)
            data = b''
            with contextlib.suppress(OSError):
                data = request.recv(4096, socket.MSG_PEEK)
            if (data.startswith((b'GET /health HTTP/', b'GET /ready HTTP/'))
                    and b'\r\n\r\n' in data and self.probes.acquire(blocking=False)):
                with self.reserve_lock:
                    self.reserved.add(request)
            else:
                with contextlib.suppress(OSError):
                    request.sendall(b'HTTP/1.0 429 Too Many Requests\r\nContent-Length: 16\r\n\r\n{"error":"busy"}')
                self.shutdown_request(request)
                return
        try:
            super().process_request(request, address)
        except Exception:
            self.release_handler(request)
            raise

    def release_handler(self, request):
        with self.reserve_lock:
            if request in self.reserved:
                self.reserved.remove(request)
                self.probes.release()
                return
        self.handlers.release()

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.release_handler(request)

    def handle_error(self, request, client_address):
        print('model transport failure', file=sys.stderr, flush=True)


# Neither getaddrinfo nor TLS negotiation is interrupted by client EOF.
# Allow a bounded number of connection attempts without queuing stale work.
_CONNECT = concurrent.futures.ThreadPoolExecutor(max_workers=8)
_CONNECT_SLOTS = threading.BoundedSemaphore(8)


def connect(conn, guard):
    if not _CONNECT_SLOTS.acquire(blocking=False):
        raise Failure(503, 'runtime_busy')
    try:
        future = _CONNECT.submit(conn.connect)
    except Exception:
        _CONNECT_SLOTS.release()
        raise
    future.add_done_callback(lambda _: _CONNECT_SLOTS.release())
    try:
        while not future.done():
            concurrent.futures.wait([future], timeout=min(.02, guard.check()))
        future.result()
        guard.check()
    except Exception:
        # A late DNS result can only open and close a socket, never send a job.
        future.add_done_callback(lambda _: conn.close())
        raise


class Guard:
    """One bounded watcher per admitted connection, including blocked reads."""
    def __init__(self, client):
        self.client = client
        self.deadline = time.monotonic() + 5
        self.upstream = None
        self.disconnected = self.uncertain = False
        self.stop = threading.Event()
        self.phase = 'read'

    def check(self):
        if self.disconnected:
            raise Failure(499, 'disconnected')
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise Failure(504, 'deadline_exceeded')
        return remaining

    def watch(self):
        poll = select.poll()
        if self.client is not None:
            poll.register(self.client, select.POLLHUP | select.POLLERR | getattr(select, 'POLLRDHUP', 0))
        while not self.stop.wait(0.02):
            if self.client is not None and poll.poll(0):
                self.disconnected = True
            if self.disconnected or time.monotonic() >= self.deadline:
                target = self.upstream if self.phase == 'work' else self.client
                if target is not None:
                    with contextlib.suppress(OSError):
                        target.shutdown(socket.SHUT_RDWR)

    def call(self, endpoint, path, data, maximum):
        url = urlsplit(endpoint)
        if url.scheme not in ('http', 'https') or not url.hostname or url.username or url.query or url.fragment:
            raise Failure(503, 'configuration_invalid')
        cls = http.client.HTTPSConnection if url.scheme == 'https' else http.client.HTTPConnection
        conn = cls(url.hostname, url.port, timeout=min(5, self.check()))
        generating = path in ('/api/chat', '/api/generate')
        try:
            connect(conn, self)
            self.upstream = conn.sock
            conn.sock.settimeout(self.check())
            # From dispatch until the complete response, losing the connection
            # leaves the fate of a generation unknown to this service.
            if generating:
                directory = marker_dir()
                fd, marker = tempfile.mkstemp(prefix='job-', dir=directory)
                os.close(fd)
                self.uncertain = True
                sync_directory(directory)
                self.check()
            conn.request('POST' if data is not None else 'GET', url.path.rstrip('/') + path,
                         data, {'Content-Type': 'application/json'})
            with conn.getresponse() as response:
                if response.status != 200:
                    raise Failure(503, 'runtime_unavailable')
                body = response.read(maximum + 1)
                if len(body) > maximum or response.length:
                    raise Failure(503, 'runtime_response_invalid')
                if generating:
                    try:
                        result = json.loads(body)
                    except ValueError:
                        raise Failure(503, 'runtime_response_invalid') from None
                    if not isinstance(result, dict) or result.get('done') is not True:
                        raise Failure(503, 'runtime_response_invalid')
                    os.unlink(marker)
                    sync_directory(directory)
                    self.uncertain = False
                return body
        except (OSError, http.client.HTTPException):
            self.check()
            raise Failure(503, 'runtime_unavailable') from None
        finally:
            self.upstream = None
            conn.close()


class Handler(BaseHTTPRequestHandler):
    def handle(self):
        self.guard = Guard(self.connection)
        self.connection.settimeout(5)
        monitor = threading.Thread(target=self.guard.watch, daemon=True)
        monitor.start()
        try:
            super().handle()
        finally:
            self.guard.stop.set()
            monitor.join()

    def log_message(self, *args):
        # BaseHTTPRequestHandler includes untrusted request text.
        pass

    def send_error(self, code, message=None, explain=None):
        self.respond(code, {'error': 'request_invalid'})

    def respond(self, status, body):
        data = json.dumps(body, allow_nan=False).encode()
        self.guard.deadline = time.monotonic() + 5
        self.guard.phase = 'write'
        print('model http status=%d' % status, file=sys.stderr, flush=True)
        try:
            self.send_response(status)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except OSError:
            self.close_connection = True

    def read_request(self):
        if self.path not in ('/v1/infer', '/v1/invoke'):
            raise Failure(404, 'route_missing')
        values = self.headers.get_all('Authorization', [])
        if len(values) != 1 or not hmac.compare_digest(values[0].encode(), self.server.authorization):
            raise Failure(401, 'unauthorized')
        if self.path[4:] not in self.server.routes:
            raise Failure(403, 'forbidden')
        lengths = self.headers.get_all('Content-Length', [])
        if 'Transfer-Encoding' in self.headers or len(lengths) != 1 or not re.fullmatch('[0-9]{1,7}', lengths[0]):
            raise Failure(400, 'request_invalid')
        length = int(lengths[0])
        if not 0 < length <= self.maximum:
            raise Failure(413, 'request_invalid')
        try:
            data = self.rfile.read(length)
            value = json.loads(data)
            if len(data) != length or not isinstance(value, dict):
                raise ValueError()
        except (ValueError, RecursionError):
            raise Failure(400, 'request_invalid') from None
        return value

    def do_GET(self):
        if self.path == '/health':
            self.respond(200, {'status': 'live', 'schema_version': '1.0'})
        elif self.path == '/ready':
            self.dispatch(False)
        else:
            self.respond(404, {'error': 'route_missing'})

    def do_POST(self):
        self.dispatch(True)

    def dispatch(self, post):
        try:
            request = self.read_request() if post else None
            self.guard.check()
            self.guard.phase = 'work'
            self.guard.deadline = time.monotonic() + self.server.timeout_seconds
            if post:
                with self.server.capacity.permit(self.guard):
                    body = self.operation(request)
            else:
                body = self.operation(None)
            self.guard.check()
            status = 200
        except Failure as error:
            status, body = error.status, {'error': error.code}
        except Exception:
            status, body = 503, {'error': 'service_unavailable'}
        if status >= 500:
            body.update(schema_version='1.0', fallback='deterministic-core')
        if status != 499:
            self.respond(status, body)
