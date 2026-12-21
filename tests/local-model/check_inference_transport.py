"""Exercise the built local-model-proposal example through a local CONNECT peer."""
import json
from pathlib import Path
import socket
import ssl
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor


def main(binary):
    request = dict(schema_version="1.0", role="test", input_contract="in",
                   output_contract="out", prompt='private\n"quoted"\\end', output_schema={})
    with tempfile.TemporaryDirectory() as directory, socket.socket() as listener:
        root = Path(directory)
        ca = root / "test ca.pem"
        key = root / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                        "-subj", "/CN=inference.invalid", "-days", "1",
                        "-addext", "subjectAltName=DNS:inference.invalid",
                        "-keyout", key, "-out", ca], check=True, capture_output=True)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(ca, key)
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(6)
        (root / ".curlrc").write_text("output = /dev/null\n")
        env = dict(PATH="/missing", HOME=directory, NO_PROXY="*", SSLKEYLOGFILE=str(root / "keys"),
                   CG_LOCAL_INFERENCE_ENDPOINT="https://inference.invalid",
                   CG_LOCAL_INFERENCE_TIMEOUT="4", CG_LOCAL_INFERENCE_CA_BUNDLE=str(ca),
                   CG_LOCAL_INFERENCE_PROXY="127.0.0.1:%d" % listener.getsockname()[1])

        def invoke(**settings):
            return subprocess.run([binary], env=env | settings, input=json.dumps(request),
                                  capture_output=True, text=True, timeout=7)

        for invalid in [dict(CG_LOCAL_INFERENCE_MAX_CONCURRENT="0"),
                        dict(CG_LOCAL_INFERENCE_MAX_ENCODED_BYTES="16777217"),
                        dict(CG_LOCAL_INFERENCE_MAX_DECODED_BYTES="-1"),
                        dict(CG_LOCAL_INFERENCE_READ_TIMEOUT="bad"),
                        dict(CG_LOCAL_INFERENCE_CONNECT_TIMEOUT="3601"),
                        dict(CG_LOCAL_INFERENCE_PROXY="user:secret@localhost:80"),
                        dict(CG_LOCAL_INFERENCE_CA_BUNDLE="relative.pem")]:
            result = invoke(**invalid)
            assert result.returncode and result.stderr.strip() == 'Error: "local inference: InvalidRequest"'

        with ThreadPoolExecutor(1) as pool:
            stalled = pool.submit(invoke, CG_LOCAL_INFERENCE_CONNECT_TIMEOUT="1")
            with listener.accept()[0]:
                response = stalled.result(timeout=3)
                assert response.stderr.strip() == 'Error: "local inference: Timeout"'
            result = pool.submit(invoke)
            conn, _ = listener.accept()
            conn.settimeout(5)
            with conn, conn.makefile("rb") as tunnel:
                assert tunnel.readline().startswith(b"CONNECT inference.invalid:443 ")
                list(iter_headers(tunnel))
                conn.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
                with tls.wrap_socket(conn, server_side=True) as secure, secure.makefile("rb") as http:
                    assert http.readline().startswith(b"POST /v1/infer ")
                    headers = dict(iter_headers(http))
                    assert json.loads(http.read(int(headers[b"content-length"]))) == request
                    secure.sendall(b"HTTP/1.1 503 Failure\r\nContent-Length: 7\r\n\r\nprivate")
            response = result.result()
            assert response.returncode and not response.stdout
            assert response.stderr.strip() == 'Error: "local inference: Unavailable"'
            assert not (root / "keys").exists()


def iter_headers(stream):
    while (line := stream.readline()) != b"\r\n":
        name, value = line.split(b":", 1)
        yield name.lower(), value.strip()


if __name__ == "__main__":
    main(sys.argv[1])
