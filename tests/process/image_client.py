import http.client
import json
import os
import signal
import ssl
import sys
import time
from pathlib import Path


def connect():
    if sys.argv[1] == "http":
        return http.client.HTTPConnection("127.0.0.1", 8082, timeout=3)
    trust = ssl.create_default_context(cafile="/root.pem")
    trust.set_alpn_protocols(["http/1.1"])
    client = http.client.HTTPSConnection("127.0.0.1", 8443, context=trust, timeout=3)
    client.connect()
    assert client.sock.version() == "TLSv1.3"
    assert client.sock.selected_alpn_protocol() == "http/1.1"
    return client


def probe(path, expected):
    end = time.monotonic() + 2
    while time.monotonic() < end:
        client.request("GET", path)
        response = client.getresponse()
        response.read()
        assert response.status in (200, 503)
        if response.status == expected:
            return
    raise AssertionError(f"{path} never reached {expected}")


def double(payload, status, expected):
    client.request("POST", "/v1/double", payload, headers)
    response = client.getresponse()
    assert response.status == status
    assert response.getheader("Cache-Control") == "no-store"
    body = json.loads(response.read())
    assert body.get("result" if status == 200 else "code") == expected


def hold():
    held = connect()
    held.request(
        "POST",
        "/v1/double",
        headers={**headers, "Content-Length": "11", "Expect": "100-continue"},
    )
    with held.sock.makefile("rb") as response:
        assert response.readline() == b"HTTP/1.1 100 Continue\r\n"
        assert response.readline() == b"\r\n"
    held.send(b"{")
    probe("/readyz", 200)
    return held


def release(held):
    held.send(b'"value":5}')
    reply = held.getresponse()
    assert reply.status == 200 and json.loads(reply.read()) == {"result": 10}
    held.close()


if __name__ == "__main__":
    expected = b"/app\0--config\0/run/nilshift/service.toml\0"
    if not __debug__ or Path("/proc/1/cmdline").read_bytes() != expected:
        raise RuntimeError(
            "Run this client with assertions in the standalone PID namespace"
        )
    assert Path("/proc/1").stat().st_uid == os.getuid() == 65532
    headers = {"Content-Type": "application/json"}
    client = connect()
    probe("/livez", 200)
    probe("/readyz", 200)
    double(b'{"value":2147483648}', 400, "invalid_request")
    held = hold()
    probe("/livez", 200)
    double(b"{", 503, "unavailable")
    release(held)
    probe("/readyz", 200)
    double(b'{"value":2147483647}', 200, 4294967294)
    pending = hold() if "otlp" in sys.argv[1] else None
    os.kill(1, signal.SIGTERM)
    if pending:
        release(pending)
    probe("/readyz", 503)
    probe("/livez", 200)
    double(b'{"value":5}', 503, "unavailable")
