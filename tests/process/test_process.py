import http.client as http
import json
import os
import select
import signal
import socket
import ssl
import subprocess
import tempfile
import time
import unittest
from contextlib import suppress
from pathlib import Path

from certificates import issue_identity
from process_support import WAIT, build, started_port, wait_for_output

HOST = "127.0.0.1"
WITHDRAW_MS = 400
WRITE_MS = 250
CLEANUP_MS = 200
SCHEDULER_MARGIN = 0.5
DOUBLE = "/v1/double"
JSON = {"Content-Type": "application/json"}
TRACE = "4bf92f3577b34da6a3ce929d0e0e4736"
PARENT = "00f067aa0ba902b7"


def settings(
    *, port: int = 0, tls: bool = False, request_ms: int = 1500, connections: int = 8,
    max_in_flight: int = 1, handshake_ms: int = 250, cleanup_ms: int = CLEANUP_MS,
) -> str:
    transport = (
        f"""
mode = "tls"
certificate_file = "sensitive-server.pem"
private_key_file = "sensitive-server.key"
handshake_timeout_ms = {handshake_ms}
"""
        if tls
        else 'mode = "loopback"'
    )
    return f"""
[server]
listen = "{HOST}:{port}"
max_connections = {connections}
max_in_flight = {max_in_flight}
max_body_bytes = 64
header_timeout_ms = 250
request_timeout_ms = {request_ms}
write_timeout_ms = {WRITE_MS}
idle_timeout_ms = 10000
[transport]
{transport}
[shutdown]
withdraw_ms = {WITHDRAW_MS}
drain_ms = {request_ms + WRITE_MS}
cleanup_ms = {cleanup_ms}
"""


class ProcessTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.root = Path(directory.name).resolve()
        cls.standalone = build(cls.root / "plain", "standalone")
        cls.https = build(cls.root / "secure", "standalone", "--features", "tls")
        cls.fixture = build(cls.root / "fixture", "process-fixture")
        issue_identity(cls.root, ca="root", server="sensitive-server")
        cls.trust = ssl.create_default_context(cafile=cls.root / "root.pem")
        cls.trust.set_alpn_protocols(["h2", "http/1.1"])

    def launch(
        self,
        binary: Path,
        *,
        stderr: int,
        port: int = 0,
        request_ms: int = 1500,
        connections: int = 8,
        max_in_flight: int = 1,
        handshake_ms: int = 250,
        cleanup_ms: int = CLEANUP_MS,
        launcher: tuple[str, ...] = (),
    ) -> None:
        self.budget = (WITHDRAW_MS + request_ms + WRITE_MS + cleanup_ms) / 1000
        config = settings(
            port=port, tls=binary == self.https, request_ms=request_ms, connections=connections,
            max_in_flight=max_in_flight, handshake_ms=handshake_ms, cleanup_ms=cleanup_ms,
        )
        (self.root / "service.toml").write_text(config)
        self.out = self.root / "stdout"
        with self.out.open("wb") as out:
            self.child = subprocess.Popen(
                [*launcher, binary, "--config", "service.toml"],
                cwd=self.root,
                stdout=out,
                stderr=stderr,
                env={"TOKIO_WORKER_THREADS": "2"},
            )
        self.addCleanup(self.reap, self.child)

    def start(
        self,
        binary: Path,
        *,
        port: int = 0,
        request_ms: int = 1500,
        connections: int = 8,
        max_in_flight: int = 1,
        handshake_ms: int = 250,
        launcher: tuple[str, ...] = (),
    ) -> None:
        self.err = self.root / "stderr"
        with self.err.open("wb") as err:
            self.launch(
                binary,
                port=port,
                request_ms=request_ms,
                connections=connections,
                max_in_flight=max_in_flight,
                handshake_ms=handshake_ms,
                stderr=err.fileno(),
                launcher=launcher,
            )
        self.port = started_port(self.child, self.err)

    @staticmethod
    def reap(child: subprocess.Popen[bytes]) -> None:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=WAIT)

    def terminate(self) -> float:
        start = time.monotonic()
        self.child.terminate()
        return start

    def finish(
        self, start: float, *, outcome: str = "drained", markers: bytes = b"",
        io_error: str | None = None,
    ) -> list[dict]:
        code = self.child.wait(timeout=self.budget + SCHEDULER_MARGIN)
        elapsed = time.monotonic() - start
        print(f"{outcome} after {elapsed:.3f}s (budget {self.budget:.3f}s)", flush=True)
        self.assertLessEqual(elapsed, self.budget + SCHEDULER_MARGIN)
        self.assertEqual(code, 0 if outcome == "drained" else 1)
        self.assertEqual(self.out.read_bytes(), markers)
        logs = self.err.read_bytes()
        for private in (b"sensitive-", b"127.0.0.1", PARENT.encode()):
            self.assertNotIn(private, logs)
        events = list(map(json.loads, logs.splitlines()))
        self.assertEqual(sum(event["fields"].get("event") == "stopped" for event in events), 1)
        self.assertEqual(events[-1]["fields"]["event"], "stopped")
        self.assertEqual(events[-1]["fields"]["outcome"], outcome)
        if io_error is None:
            self.assertNotIn("io_error_kind", events[-1]["fields"])
        else:
            self.assertEqual(events[-1]["fields"]["io_error_kind"], io_error)
        self.assert_listener_closed(self.port)
        return events

    def assert_listener_closed(self, port: int) -> None:
        with self.assertRaises(ConnectionRefusedError):
            socket.create_connection((HOST, port), timeout=WAIT).close()

    def connect(self, *, tls: bool = False) -> http.HTTPConnection:
        if tls:
            client = http.HTTPSConnection(HOST, self.port, context=self.trust, timeout=WAIT)
        else:
            client = http.HTTPConnection(HOST, self.port, timeout=WAIT)
        self.addCleanup(client.close)
        client.connect()
        return client

    def problem(self, response: http.HTTPResponse, status: int, code: str) -> None:
        self.assertEqual(response.status, status)
        self.assertEqual(response.getheader("Cache-Control"), "no-store")
        self.assertEqual(response.getheader("Content-Type"), "application/problem+json")
        body = json.loads(response.read())
        self.assertEqual(body["status"], status)
        self.assertEqual(body["code"], code)
        self.assertTrue(body["title"])
        self.assertNotIn("sensitive-", str(body))

    def probe(self, client: http.HTTPConnection, path: str, status: int = 200) -> None:
        client.request("GET", path)
        reply = client.getresponse()
        self.assertEqual(reply.status, status)
        if status == 200:
            self.assertEqual(reply.read(), b"")
        else:
            self.problem(reply, status, "unavailable")

    def stderr_pipe(self) -> tuple[int, int]:
        reader, writer = os.pipe()
        self.addCleanup(os.close, reader)
        self.addCleanup(os.close, writer)
        return reader, writer

    def fill_pipe(self, writer: int) -> None:
        os.set_blocking(writer, False)
        with self.assertRaises(BlockingIOError):
            while True:
                os.write(writer, bytes(4096))
        os.set_blocking(writer, True)

    def test_full_stderr_does_not_block_startup_failure(self) -> None:
        _, writer = self.stderr_pipe()
        self.fill_pipe(writer)
        result = subprocess.run([self.standalone], stderr=writer, timeout=WAIT, check=False)
        self.assertEqual(result.returncode, 1)

    def test_full_stderr_does_not_block_requests_or_exit(self) -> None:
        reader, writer = self.stderr_pipe()
        self.launch(self.standalone, request_ms=250, stderr=writer)
        self.assertTrue(select.select([reader], [], [], WAIT)[0])
        self.port = json.loads(os.read(reader, 4096))["fields"]["port"]
        self.fill_pipe(writer)
        client = self.connect()
        sock = client.sock
        for _ in range(512):
            self.probe(client, "/livez")
        self.assertIs(client.sock, sock)
        start = self.terminate()
        self.assertEqual(self.child.wait(timeout=self.budget + SCHEDULER_MARGIN), 0)
        self.assertLessEqual(time.monotonic() - start, self.budget + SCHEDULER_MARGIN)
        self.assert_listener_closed(self.port)

    def test_expired_signal_budget_leaves_no_fresh_cleanup_wait(self) -> None:
        reader, writer = self.stderr_pipe()
        self.launch(self.fixture, request_ms=250, cleanup_ms=1500, stderr=writer)
        self.assertTrue(select.select([reader], [], [], WAIT)[0])
        self.port = json.loads(os.read(reader, 4096))["fields"]["port"]
        self.fill_pipe(writer)
        self.connect().request("POST", "/stuck")
        wait_for_output(self.child, self.out, b"blocked\n")
        probe = self.connect()
        self.terminate()
        self.await_readiness(probe, 503)
        self.child.send_signal(signal.SIGSTOP)
        try:
            with self.assertRaises(subprocess.TimeoutExpired):
                self.child.wait(timeout=self.budget)
        finally:
            self.child.send_signal(signal.SIGCONT)
        self.assertEqual(self.child.wait(timeout=SCHEDULER_MARGIN), 1)
        self.assert_listener_closed(self.port)

    def exhaust_descriptors(self) -> None:
        for _ in range(32):
            try:
                sock = socket.create_connection((HOST, self.port), timeout=WAIT)
            except (ConnectionRefusedError, ConnectionResetError):
                break
            self.addCleanup(sock.close)

    def test_listener_failure_reports_io_category(self) -> None:
        self.start(
            self.standalone,
            connections=32,
            launcher=("/bin/sh", "-c", 'ulimit -n 32 && exec "$@"', "limited-server"),
        )
        start = time.monotonic()
        self.exhaust_descriptors()
        events = self.finish(start, outcome="accept_failed", io_error="TooManyOpenFiles")
        self.assertEqual(events[-1]["level"], "INFO")

    def test_listener_failure_is_preserved_when_drain_expires(self) -> None:
        self.start(
            self.fixture,
            connections=32,
            request_ms=250,
            launcher=("/bin/sh", "-c", 'ulimit -n 32 && exec "$@"', "limited-server"),
        )
        client = self.connect()
        client.request("POST", "/stuck")
        wait_for_output(self.child, self.out, b"blocked\n")
        start = time.monotonic()
        self.exhaust_descriptors()
        self.finish(start, outcome="drain_timeout", markers=b"blocked\n", io_error="TooManyOpenFiles")

    def test_listener_failure_during_withdrawal_keeps_signal_deadline(self) -> None:
        self.start(
            self.fixture,
            connections=32,
            max_in_flight=2,
            request_ms=250,
            launcher=("/bin/sh", "-c", 'ulimit -n 32 && exec "$@"', "limited-server"),
        )
        self.connect().request("POST", "/stuck")
        wait_for_output(self.child, self.out, b"blocked\n")
        probe = self.connect()
        self.probe(probe, "/readyz")
        start = self.terminate()
        self.await_readiness(probe, 503)
        self.exhaust_descriptors()
        self.finish(start, outcome="drain_timeout", markers=b"blocked\n", io_error="TooManyOpenFiles")
        self.assertGreaterEqual(time.monotonic() - start, self.budget - CLEANUP_MS / 1000)

    def test_runtime_panic_drains_the_sanitized_event(self) -> None:
        (self.root / "service.toml").write_text(settings())
        result = subprocess.run(
            [self.standalone, "--config", "service.toml"],
            cwd=self.root, env={"TOKIO_WORKER_THREADS": "0"},
            capture_output=True, timeout=WAIT, check=False,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(json.loads(result.stderr)["fields"], {"event": "panic", "service": "standalone"})

    def test_startup_rejects_bad_inputs_before_binding_and_reuses_port(self) -> None:
        def rejected(binary: Path, expected: str, *args: str) -> str:
            result = subprocess.run(
                [binary, *args], cwd=self.root, capture_output=True, timeout=WAIT, check=False
            )
            self.assertEqual(result.returncode, 1)
            self.assertEqual(result.stdout, b"")
            self.assertNotIn(b"sensitive-", result.stderr)
            fields = json.loads(result.stderr)["fields"]
            self.assertEqual(fields["event"], "startup_failed")
            self.assertEqual(fields["class"], expected)
            return fields["field"]

        self.assertEqual(
            rejected(self.standalone, "invalid_arguments", "--config", "sensitive-input", "extra"),
            "--config",
        )
        args = ("--config", "sensitive-config.toml")
        config = self.root / args[1]
        with socket.create_server((HOST, 0)) as busy:
            port = busy.getsockname()[1]
            invalid = settings(port=port) + 'unknown = "sensitive-value"\n'
            bad_key = self.root / "sensitive-bad.key"
            broken = settings(port=port, tls=True).replace("sensitive-server.key", bad_key.name)
            config.write_text(invalid)
            rejected(self.standalone, "invalid_config", *args)
            missing = settings(port=port, tls=True).replace("sensitive-server", "sensitive-missing")
            config.write_text(missing)
            self.assertEqual(
                rejected(self.https, "open_failed", *args), "transport.certificate_file"
            )
            config.write_text(broken)
            self.assertEqual(
                rejected(self.https, "open_failed", *args), "transport.private_key_file"
            )
            bad_key.write_text("sensitive-broken-key")
            rejected(self.https, "invalid_identity", *args)
            self.assertEqual(
                rejected(self.standalone, "unsupported_feature", *args), "transport.mode"
            )
            config.write_text(
                settings(port=port)
                + '\n[telemetry.otlp]\nendpoint = "https://127.0.0.1:4318"\n'
                + 'ca_file = "sensitive-missing.pem"\nexport_timeout_ms = 500\n'
            )
            self.assertEqual(
                rejected(self.standalone, "unsupported_feature", *args), "telemetry.otlp"
            )
            config.write_text(settings(port=port))
            rejected(self.standalone, "bind_failed", *args)
        config.write_text(invalid)
        rejected(self.standalone, "invalid_config", *args)
        self.assert_listener_closed(port)
        config.write_text(broken)
        rejected(self.https, "invalid_identity", *args)
        self.assert_listener_closed(port)
        self.start(self.standalone, port=port)
        self.assertEqual(self.port, port)
        self.probe(self.connect(), "/readyz")
        self.finish(self.terminate())

    def test_same_wire_contract_and_trace_privacy_over_http_and_https(self) -> None:
        for binary in (self.standalone, self.https):
            with self.subTest(tls=binary == self.https):
                self.start(binary)
                client = self.connect(tls=binary == self.https)
                sock = client.sock
                if binary == self.https:
                    if not isinstance(sock, ssl.SSLSocket):
                        self.fail("expected a TLS socket")
                    self.assertEqual(sock.version(), "TLSv1.3")
                    self.assertEqual(sock.selected_alpn_protocol(), "http/1.1")
                for value, expected in (
                    (5, 10),
                    (2147483647, 4294967294),
                ):
                    client.request("POST", DOUBLE, f'{{"value":{value}}}'.ljust(64), JSON)
                    reply = client.getresponse()
                    self.assertEqual(reply.version, 11)
                    self.assertEqual(reply.status, 200)
                    self.assertEqual(reply.getheader("Cache-Control"), "no-store")
                    self.assertEqual(reply.getheader("Content-Type"), "application/json")
                    self.assertEqual(json.loads(reply.read()), {"result": expected})
                self.assertIs(client.sock, sock)
                client.request("GET", DOUBLE)
                reply = client.getresponse()
                self.problem(reply, 405, "method_not_allowed")
                self.assertEqual(reply.getheader("Allow"), "POST")
                client.request(
                    "GET", "/sensitive-route", headers={"traceparent": "sensitive-parent"}
                )
                self.problem(client.getresponse(), 404, "not_found")
                headers = {
                    **JSON,
                    "Authorization": "Bearer sensitive-token",
                    "Cookie": "a=sensitive-cookie",
                    "traceparent": f"00-{TRACE}-{PARENT}-01",
                    "tracestate": "vendor=sensitive-state",
                    "baggage": "user=sensitive-user",
                }
                client.request(
                    "POST", DOUBLE + "?sensitive-query", b'{"value":"sensitive-body"}', headers
                )
                self.problem(client.getresponse(), 400, "invalid_request")
                client.request("POST", DOUBLE, b"{", {"Content-Type": "text/plain"})
                self.problem(client.getresponse(), 415, "unsupported_media_type")
                client.request(
                    "POST", DOUBLE, [b'{"value":5}'.ljust(64), b" "], JSON, encode_chunked=True
                )
                self.problem(client.getresponse(), 413, "too_large")
                events = self.finish(self.terminate())
                missing, invalid = [e for e in events if e["fields"].get("status") in (404, 400)]
                unknown = missing["spans"][0]
                self.assertNotIn("route", unknown)
                self.assertRegex(unknown["trace_id"], "^[0-9a-f]{32}$")
                self.assertNotIn(unknown["trace_id"], (TRACE, "0" * 32))
                span = invalid["spans"][0]
                self.assertEqual(span["service"], "standalone")
                self.assertEqual(span["method"], "POST")
                self.assertEqual(span["route"], DOUBLE)
                self.assertEqual(span["trace_id"], TRACE)
                self.assertRegex(span["span_id"], "^[0-9a-f]{16}$")
                self.assertNotEqual(span["span_id"], "0" * 16)
                self.assertEqual(invalid["fields"]["outcome"], "responded")
                self.assertGreaterEqual(invalid["fields"]["duration_ms"], 0)

    def test_tls_rejects_untrusted_wrong_name_and_plaintext_and_reclaims_handshake(self) -> None:
        self.start(self.https, connections=1)
        without_ca = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        for context, name in ((without_ca, HOST), (self.trust, "wrong.invalid")):
            with (
                socket.create_connection((HOST, self.port), timeout=WAIT) as sock,
                self.assertRaises(ssl.SSLCertVerificationError),
            ):
                context.wrap_socket(sock, server_hostname=name).close()
        for data in (b"GET /livez HTTP/1.1\r\nHost: test\r\n\r\n", b"\x16\x03"):
            with socket.create_connection((HOST, self.port), timeout=WAIT) as sock:
                sock.sendall(data)
                with suppress(ConnectionResetError):
                    self.assertIn(sock.recv(1), (b"", b"\x15"))
        self.probe(self.connect(tls=True), "/readyz")
        self.finish(self.terminate())

    def test_shutdown_cancels_an_incomplete_tls_handshake_before_drain_expires(self) -> None:
        self.start(self.https, request_ms=250, connections=2, handshake_ms=10000)
        with socket.create_connection((HOST, self.port), timeout=WAIT) as partial:
            partial.sendall(b"\x16\x03")
            client = self.connect(tls=True)
            self.probe(client, "/readyz")
            client.close()
            self.finish(self.terminate())
            with suppress(ConnectionResetError):
                self.assertEqual(partial.recv(1), b"")

    def test_early_rejection_does_not_wait_for_body_or_reuse_connection(self) -> None:
        self.start(self.standalone, request_ms=350, connections=1)
        with socket.create_connection((HOST, self.port), timeout=WAIT) as sock:
            sock.sendall(b"GET /livez HTTP/1.1\r\n")
            self.assertEqual(sock.recv(1), b"")
        for media, length, status, code in (
            ("text/plain", 5, 415, "unsupported_media_type"),
            ("text/plain", 65, 415, "unsupported_media_type"),
            ("application/json", 65, 413, "too_large"),
            ("application/json", 5, 408, "request_timeout"),
        ):
            with socket.create_connection((HOST, self.port), timeout=WAIT) as sock:
                sock.sendall(
                    (
                        f"POST {DOUBLE} HTTP/1.1\r\nHost: test\r\n"
                        f"Content-Type: {media}\r\nContent-Length: {length}\r\n\r\n"
                    ).encode()
                )
                with http.HTTPResponse(sock) as reply:
                    reply.begin()
                    self.problem(reply, status, code)
                    self.assertEqual(reply.getheader("Connection"), "close")
                sock.settimeout(1)
                self.assertEqual(sock.recv(1), b"")
        self.probe(self.connect(), "/readyz")
        self.finish(self.terminate())

    def hold(self) -> http.HTTPConnection:
        client = self.connect()
        client.request("POST", "/hold", b"a", {"Content-Length": "2"})
        wait_for_output(self.child, self.out, b"entered\n")
        return client

    def release(self, client: http.HTTPConnection) -> None:
        client.send(b"b")
        reply = client.getresponse()
        self.assertEqual(reply.status, 200)
        self.assertEqual(reply.read(), b"ab")

    def await_readiness(self, client: http.HTTPConnection, expected: int) -> None:
        end = time.monotonic() + WAIT
        while time.monotonic() < end:
            client.request("GET", "/readyz")
            reply = client.getresponse()
            reply.read()
            self.assertIn(reply.status, (200, 503))
            if reply.status == expected:
                return
        self.fail(f"readiness did not reach {expected}")

    def test_saturation_is_reversible_and_rejection_never_enters_handler(self) -> None:
        self.start(self.fixture)
        client = self.connect()
        self.probe(client, "/livez")
        self.probe(client, "/readyz")
        held = self.hold()
        self.probe(client, "/readyz")
        self.probe(client, "/livez")
        client.request("POST", "/work")
        self.problem(client.getresponse(), 503, "unavailable")
        self.assertEqual(self.out.read_bytes(), b"entered\n")
        self.release(held)
        self.probe(client, "/readyz")
        client.request("POST", "/work")
        reply = client.getresponse()
        self.assertEqual(reply.status, 200)
        self.assertEqual(reply.read(), b"")
        events = self.finish(self.terminate(), markers=b"entered\nworked\n")
        refusals = [e["fields"]["outcome"] for e in events if e["fields"].get("status") == 503]
        self.assertEqual(refusals, ["admission_rejected"])

    def test_interrupted_upload_releases_slot_and_saturation_precedes_decoding(self) -> None:
        self.start(self.standalone, request_ms=4000)
        client = self.connect()
        sender = self.connect()
        sender.request(
            "POST", DOUBLE, headers={**JSON, "Content-Length": "10", "Expect": "100-continue"}
        )
        with sender.sock.makefile("rb") as response:
            self.assertIn(b"100 Continue", response.readline())
            self.assertEqual(response.readline(), b"\r\n")
        sender.send(b"{")
        self.probe(client, "/readyz")
        client.request("POST", DOUBLE, b"{", JSON)
        refusal = client.getresponse()
        self.problem(refusal, 503, "unavailable")
        self.assertEqual(refusal.getheader("Connection"), "close")
        sender.close()
        end = time.monotonic() + 1
        while time.monotonic() < end:
            client.request("POST", DOUBLE, b'{"value":5}', JSON)
            reply = client.getresponse()
            if reply.status == 200:
                self.assertEqual(json.loads(reply.read()), {"result": 10})
                break
            self.problem(reply, 503, "unavailable")
            self.assertEqual(reply.getheader("Connection"), "close")
        else:
            self.fail("interrupted upload did not release admission")
        self.finish(self.terminate())

    def test_withdrawal_denies_work_on_reused_socket_with_free_capacity(self) -> None:
        self.start(self.fixture)
        client = self.connect()
        sock = client.sock
        self.probe(client, "/readyz")
        start = self.terminate()
        self.await_readiness(client, 503)
        self.probe(client, "/livez")
        client.request("POST", "/work")
        self.problem(client.getresponse(), 503, "unavailable")
        self.assertIs(client.sock, sock)
        self.assertEqual(sock.recv(1), b"")
        events = self.finish(start)
        refusals = [e["fields"]["outcome"] for e in events if e["fields"].get("status") == 503]
        self.assertEqual(refusals, ["admission_rejected", "admission_rejected"])

    def test_sigint_withdraws_readiness_and_drains(self) -> None:
        self.start(self.standalone)
        client = self.connect()
        self.probe(client, "/readyz")
        start = time.monotonic()
        self.child.send_signal(signal.SIGINT)
        self.await_readiness(client, 503)
        self.finish(start)

    def test_accepted_work_finishes_after_listener_closes_despite_second_signal(self) -> None:
        self.start(self.fixture)
        held = self.hold()
        idle = self.connect()
        self.probe(idle, "/livez")
        start = self.terminate()
        self.assertEqual(idle.sock.recv(1), b"")
        self.assert_listener_closed(self.port)
        self.child.send_signal(signal.SIGINT)
        self.release(held)
        self.finish(start, markers=b"entered\n")

    def test_noncooperative_work_exhausts_drain_and_fails_process(self) -> None:
        self.start(self.fixture, request_ms=250)
        client = self.connect()
        client.request("POST", "/stuck")
        wait_for_output(self.child, self.out, b"blocked\n")
        start = self.terminate()
        self.finish(start, outcome="drain_timeout", markers=b"blocked\n")
        self.assertGreaterEqual(time.monotonic() - start, self.budget - CLEANUP_MS / 1000)
        self.assertEqual(client.sock.recv(1), b"")

    def test_handler_timeout_is_reported_as_responded_and_releases_capacity(self) -> None:
        self.start(self.fixture, request_ms=250)
        client = self.connect()
        client.request("POST", "/pending")
        self.problem(client.getresponse(), 503, "unavailable")
        client.request("POST", "/work")
        self.assertEqual(client.getresponse().status, 200)
        events = self.finish(self.terminate(), markers=b"worked\n")
        timeouts = [e["fields"]["outcome"] for e in events if e["fields"].get("status") == 503]
        self.assertEqual(timeouts, ["responded"])

    def test_slow_reader_loses_socket_and_next_connection_is_served(self) -> None:
        self.start(self.fixture, connections=1)
        slow = self.connect()
        slow.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        slow.request("GET", "/large")
        with slow.getresponse() as reply:
            self.assertEqual(reply.status, 200)
            self.assertEqual(reply.read(1), b"\x01")
            self.probe(self.connect(), "/livez")
            slow.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1024 * 1024)
            with self.assertRaises((http.IncompleteRead, ConnectionResetError)):
                reply.read()
        self.finish(self.terminate())

    def test_panic_is_safe_and_capacity_recovers(self) -> None:
        self.start(self.fixture)
        client = self.connect()
        client.request("POST", "/panic")
        self.problem(client.getresponse(), 500, "internal")
        client.request("POST", "/work")
        self.assertEqual(client.getresponse().status, 200)
        events = self.finish(self.terminate(), markers=b"worked\n")
        self.assertIn("panic", [e["fields"]["event"] for e in events])


if __name__ == "__main__":
    unittest.main(verbosity=2)
