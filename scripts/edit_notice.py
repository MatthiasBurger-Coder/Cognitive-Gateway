"""Operator-side status channel for direct advisory hooks in noninteractive clients."""
from contextlib import contextmanager
import os
from pathlib import Path
import socket
import sys
import threading

WARNING = "CG unavailable. Continuing unassisted."


def notify(directory):
    # One private directory per profile. No task or model data crosses this socket.
    with socket.socket(socket.AF_UNIX) as channel:
        channel.settimeout(0.5)
        channel.connect(str(directory / "advisory.sock"))
        channel.sendall(b"!")
        if channel.recv(1) != b"+":
            raise OSError("Unacknowledged warning")


@contextmanager
def notices(directory, stream):
    directory = directory.absolute()
    address = directory / "advisory.sock"
    if (directory.resolve() != directory or directory.stat().st_uid != os.getuid()
            or directory.stat().st_mode & 0o077):
        raise PermissionError("Use the private task directory")
    stop = threading.Event()
    with socket.socket(socket.AF_UNIX) as server:
        server.bind(str(address))
        bound = address.lstat()
        server.listen(1)
        server.settimeout(0.1)

        def listen():
            while not stop.is_set():
                try:
                    channel, _ = server.accept()
                    with channel:
                        channel.settimeout(0.5)
                        if channel.recv(1) == b"!":
                            print(WARNING, file=stream, flush=True)
                            channel.sendall(b"+")
                except OSError:
                    continue

        worker = threading.Thread(target=listen, daemon=True)
        worker.start()
        try:
            yield
        finally:
            stop.set()
            worker.join(timeout=1)
            if address.exists() and os.path.samestat(bound, address.lstat()):
                address.unlink()


if __name__ == "__main__":
    with notices(Path(sys.argv[1]), sys.stderr):
        print("Listening for advisory warnings. Press Ctrl+C to stop.", file=sys.stderr)
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            pass
