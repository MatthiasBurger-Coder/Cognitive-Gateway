"""Exercise the daemon against a private CA and a disposable PostgreSQL restart."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import time

CognitiveTestHost = runpy.run_path(str(Path(__file__).with_name("cognitive-test-host.py")))["CognitiveTestHost"]


def restart(container):
    subprocess.run(["docker", "restart", container], check=True, timeout=30)
    for _ in range(60):
        if subprocess.run(["docker", "exec", container, "pg_isready", "-U", "cognitive_gateway"],
                          capture_output=True).returncode == 0:
            return
        time.sleep(0.25)
    raise RuntimeError("PostgreSQL restart failed")


def configure_tls(directory, container):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=directory, check=True, stderr=subprocess.PIPE)

    common = ["-newkey", "rsa:2048", "-nodes", "-days", "1"]
    openssl("req", "-x509", *common, "-subj", "/CN=test-ca", "-keyout", "ca.key", "-out", "ca.pem")
    openssl("req", "-new", *common, "-subj", "/CN=test-db", "-keyout", "server.key", "-out", "server.csr")
    (directory / "extensions").write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-CAcreateserial", "-extfile", "extensions", "-out", "server.crt", "-days", "1")
    for name in ("server.key", "server.crt"):
        subprocess.run(["docker", "exec", "-i", "-u", "postgres", container, "sh", "-ec",
                        f'umask 077; cat > "$PGDATA/{name}"'], check=True, input=(directory / name).read_bytes())
    subprocess.run(["docker", "exec", "-u", "postgres", container, "psql", "-U", "cognitive_gateway",
                    "-c", "ALTER SYSTEM SET ssl = on"], check=True)
    restart(container)


def main():
    with tempfile.TemporaryDirectory() as tmp, CognitiveTestHost() as host:
        directory = Path(tmp)
        configure_tls(directory, host.name)
        signal = directory / "restart"
        env = {**os.environ, **host.environment, "CG_POSTGRES_CA_FILE": str(directory / "ca.pem"),
               "CG_COGNITIVE_TEST_DATABASE": host.environment["CG_COGNITIVE_TEST_DATABASE"].replace(" sslmode=disable", ""),
               "CG_POSTGRES_POOL_MAX": "2", "CG_POSTGRES_POOL_TIMEOUT_MS": "1000",
               "CG_TEST_RESTART_SIGNAL": str(signal)}
        command = ["cargo", "test", "--locked", "-p", "gateway-daemon", "--lib",
                   "database::tests::verified_pool_lifecycle", "--", "--ignored", "--exact"]
        with subprocess.Popen(command, env=env) as test:
            while not signal.exists():
                if test.poll() is not None:
                    raise RuntimeError("test ended before the restart check")
                time.sleep(0.1)
            restart(host.name)
            signal.unlink()
            if test.wait(timeout=30):
                raise RuntimeError("TLS lifecycle test failed")


if __name__ == "__main__":
    main()
