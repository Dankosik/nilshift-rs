"""Build standalone or pass a binary with OTLP enabled. Requires TLS 1.3 Python and OpenSSL."""

import json
import os
import queue
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from contextlib import closing, contextmanager
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from certificates import issue_ca, issue_identity
from process_support import build, started_port

BINARY = Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 else None
TRACE = "4bf92f3577b34da6a3ce929d0e0e4736"
PARENT = "00f067aa0ba902b7"
HEADERS = {
    "Content-Type": "application/json",
    "traceparent": f"00-{TRACE}-{PARENT}-01",
    "authorization": "private-token",
    "tracestate": "vendor=private-trace",
    "baggage": "key=private-data",
}


class Collector(ThreadingHTTPServer):
    daemon_threads = False

    def get_request(self):
        conn, peer = super().get_request()
        conn.settimeout(3)
        self.connections.append(conn.recv(1, socket.MSG_PEEK))
        try:
            return self.tls.wrap_socket(conn, server_side=True), peer
        except ssl.SSLError:
            self.failed_tls.set()
            raise


class Receiver(BaseHTTPRequestHandler):
    def do_POST(self):
        payload = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.received.append((self.path, str(self.headers), json.loads(payload)))
        self.server.arrivals.put(self.path)
        if self.server.release.wait(15) and not self.server.discard.is_set():
            status, body = self.server.replies.get(self.path, (200, b"{}"))
            self.send_response_only(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)


def attributes(item):
    return {entry["key"]: next(iter(entry["value"].values())) for entry in item["attributes"]}


def request(port, path="/v1/double?private-query", body='{"value":5}'):
    with closing(HTTPConnection("127.0.0.1", port, timeout=2)) as client:
        client.request("GET" if body is None else "POST", path, body, HEADERS)
        response = client.getresponse()
        return response.status, response.read()


class Export(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.folder = Path(temp.name).resolve()
        cls.binary = BINARY or build(cls.folder / "otlp", "standalone", "--features", "tls,otlp")
        issue_identity(cls.folder, ca="ca", server="leaf")
        issue_ca(cls.folder, "untrusted")

    def setUp(self):
        server = self.server = Collector(("127.0.0.1", 0), Receiver)
        self.addCleanup(server.server_close)
        server.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        server.tls.load_cert_chain(self.folder / "leaf.pem", self.folder / "leaf.key")
        server.connections = []
        server.failed_tls = threading.Event()
        server.received = []
        server.replies = {}
        server.arrivals = queue.Queue()
        server.release = threading.Event()
        server.discard = threading.Event()
        server.release.set()
        worker = threading.Thread(target=server.serve_forever, args=(0.02,))
        worker.start()
        self.addCleanup(worker.join)
        self.addCleanup(server.shutdown)
        self.addCleanup(server.release.set)
        self.addCleanup(server.discard.set)
        self.origin = f"https://127.0.0.1:{server.server_port}"

    def command(self, ca="ca.pem", endpoint=None, timeout=500, port=0, slots=1):
        config = self.folder / "config.toml"
        settings = f"""
[server]
listen = "127.0.0.1:{port}"
max_connections = 16
max_in_flight = {slots}
max_body_bytes = 4096
header_timeout_ms = 1000
request_timeout_ms = 300
write_timeout_ms = 100
idle_timeout_ms = 5000
[transport]
mode = "loopback"
[shutdown]
withdraw_ms = 100
drain_ms = 400
cleanup_ms = 1000
"""
        if ca:
            settings += f"""
[telemetry.otlp]
endpoint = "{endpoint or self.origin}"
ca_file = "{self.folder / ca}"
export_timeout_ms = {timeout}
"""
        config.write_text(settings)
        return [self.binary, "--config", config]

    @contextmanager
    def service(self, **args):
        env = dict(
            os.environ,
            OTEL_SERVICE_NAME="private-name",
            OTEL_RESOURCE_ATTRIBUTES="token=private-resource",
            OTEL_EXPORTER_OTLP_HEADERS="authorization=private-env",
            OTEL_EXPORTER_OTLP_ENDPOINT="https://127.0.0.1:1"
            if args.get("ca", True)
            else self.origin,
            OTEL_BSP_MAX_QUEUE_SIZE="1",
            OTEL_TRACES_SAMPLER="always_off" if args.get("ca", True) else "always_on",
        )
        log = self.folder / "stderr"
        with log.open("wb") as err, subprocess.Popen(
            self.command(**args), env=env, stdout=subprocess.PIPE, stderr=err, text=True
        ) as process:
            try:
                yield started_port(process, log)
                start = time.monotonic()
                process.terminate()
                self.assertEqual(process.wait(timeout=3), 0)
                self.elapsed = time.monotonic() - start
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
            self.assertEqual(process.stdout.read(), "")
        self.logs = list(map(json.loads, log.read_bytes().splitlines()))
        self.assertEqual(self.logs[-1]["fields"]["outcome"], "drained")
        self.assertNotIn("private-", str(self.logs) + str(self.server.received))

    def signals(self):
        spans = []
        metrics = {}
        for path, headers, payload in self.server.received:
            self.assertIn("content-type: application/json", headers.lower())
            if path == "/v1/traces":
                (resource,) = payload["resourceSpans"]
                for scope in resource["scopeSpans"]:
                    spans.extend(scope["spans"])
            else:
                self.assertEqual(path, "/v1/metrics")
                (resource,) = payload["resourceMetrics"]
                for scope in resource["scopeMetrics"]:
                    metrics.update({m["name"]: m for m in scope["metrics"]})
            self.assertEqual(attributes(resource["resource"]), {"service.name": "standalone"})
        return spans, metrics

    def assert_calculation(self, port):
        status, body = request(port)
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body), {"result": 10})

    def healthy(self, port):
        self.assert_calculation(port)
        self.assertEqual(request(port, "/readyz", None), (200, b""))

    def test_wire(self):
        with self.service() as port:
            self.assert_calculation(port)
            self.assertEqual(request(port, "/private-id?private-query", None)[0], 404)
            self.assertEqual(request(port, body="private-body")[0], 400)
        self.assertEqual({p for p, _, _ in self.server.received}, {"/v1/traces", "/v1/metrics"})
        self.assertNotIn("export_shutdown_incomplete", str(self.logs))
        spans, metrics = self.signals()
        self.assertEqual(len(spans), 3)
        expected = {
            "http.request.method": "POST",
            "http.route": "/v1/double",
            "http.response.status_code": "200",
            "outcome": "responded",
        }
        (successful,) = [s for s in spans if attributes(s) == expected]
        self.assertEqual(successful["kind"], 2)
        self.assertEqual(successful["traceId"], TRACE)
        self.assertEqual(successful["parentSpanId"], PARENT)
        local = self.logs[1]["spans"][0]
        self.assertEqual(local["trace_id"], TRACE)
        self.assertEqual(local["span_id"], successful["spanId"])
        self.assertNotEqual(local["span_id"], PARENT)
        duration = metrics["http.server.request.duration"]
        self.assertEqual(duration["unit"], "s")
        points = duration["histogram"]["dataPoints"]
        self.assertEqual(len(points), 3)
        (success_point,) = [p for p in points if attributes(p) == expected]
        self.assertEqual(int(success_point["count"]), 1)
        self.assertAlmostEqual(success_point["sum"] * 1000, self.logs[1]["fields"]["duration_ms"])
        errors = metrics["http.server.request.failures"]["sum"]["dataPoints"]
        self.assertCountEqual(
            [attributes(p)["http.response.status_code"] for p in errors], ["400", "404"]
        )
        for point in points + errors + spans:
            labels = attributes(point)
            self.assertLessEqual(labels.keys(), expected.keys())
            if labels["http.response.status_code"] == "404":
                self.assertNotIn("http.route", labels)
            self.assertNotIn(TRACE, str(labels))
            self.assertNotIn(local["span_id"], str(labels))

    def test_disabled(self):
        with self.service(ca=None) as port:
            self.healthy(port)
        self.assertEqual(self.logs[1]["spans"][0]["trace_id"], TRACE)
        self.assertEqual(self.server.connections, [])

    def test_admission_rejection(self):
        with self.service() as port:
            with socket.create_connection(("127.0.0.1", port), timeout=2) as slow:
                slow.sendall(
                    b"POST /v1/double HTTP/1.1\r\nHost: localhost\r\n"
                    b"Content-Type: application/json\r\nContent-Length: 11\r\n"
                    b"Expect: 100-continue\r\n\r\n"
                )
                with slow.makefile("rb") as responses:
                    self.assertIn(b"100 Continue", responses.readline())
                    self.assertEqual(responses.readline(), b"\r\n")
                    self.assertEqual(request(port)[0], 503)
                    slow.sendall(b'{"value":5}')
                    self.assertIn(b"200 OK", responses.readline())
            self.healthy(port)
        spans, metrics = self.signals()
        errors = metrics["http.server.request.failures"]["sum"]["dataPoints"]
        (point,) = errors
        self.assertEqual(attributes(point)["outcome"], "admission_rejected")
        self.assertEqual(attributes(point)["http.response.status_code"], "503")
        (refusal,) = [span for span in spans if attributes(span) == attributes(point)]
        self.assertEqual(refusal["status"]["code"], 2)

    def test_startup_failures(self):
        (self.folder / "bad.pem").write_text("private-ca")
        ca = (self.folder / "ca.pem").read_bytes()
        (self.folder / "joined.pem").write_bytes(ca.rstrip() + ca)
        (self.folder / "mixed.pem").write_bytes(ca + (self.folder / "leaf.key").read_bytes())
        for args, category, field in [
            ({"ca": "private-missing.pem"}, "open_failed", "telemetry.otlp.ca_file"),
            ({"ca": "bad.pem"}, "invalid_trust", "telemetry.otlp.ca_file"),
            ({"ca": "joined.pem"}, "invalid_trust", "telemetry.otlp.ca_file"),
            ({"ca": "mixed.pem"}, "invalid_trust", "telemetry.otlp.ca_file"),
            ({"endpoint": "https://-collector.example:4318"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"ca": "leaf.pem"}, "invalid_trust", "telemetry.otlp.ca_file"),
            ({"endpoint": "http://127.0.0.1:4318"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"endpoint": "https:localhost"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"endpoint": "https://local\thost"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"endpoint": "https://private-token@localhost"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"endpoint": self.origin + "?private-query"}, "invalid_config", "telemetry.otlp.endpoint"),
            ({"slots": 2**63 - 1}, "invalid_config", "server"),
            ({"port": self.server.server_port}, "bind_failed", "server.listen"),
        ]:
            with self.subTest(args=args):
                result = subprocess.run(
                    self.command(**args), check=False, capture_output=True, timeout=1.75, text=True
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                self.assertNotIn("private-", result.stderr)
                fields = json.loads(result.stderr)["fields"]
                self.assertEqual(fields["event"], "startup_failed")
                self.assertEqual(fields["class"], category)
                self.assertEqual(fields["field"], field)
        self.assertEqual(self.server.connections, [])

    def test_untrusted_receiver(self):
        with self.service(ca="untrusted.pem") as port:
            self.healthy(port)
            self.assertTrue(self.server.failed_tls.wait(4))
            self.healthy(port)
        self.assertTrue(self.server.connections)
        self.assertEqual(set(self.server.connections), {b"\x16"})
        self.assertEqual(self.server.received, [])

    def assert_shutdown_warning(self, reason):
        warnings = [
            event for event in self.logs
            if event["fields"].get("event") == "export_shutdown_incomplete"
        ]
        self.assertEqual(len(warnings), 1)
        self.assertEqual(warnings[0]["level"], "WARN")
        self.assertEqual(warnings[0]["fields"]["reason"], reason)

    def test_unset_and_zero_rejections_are_successful(self):
        for traces, metrics in [
            (None, {"rejectedDataPoints": None}),
            ({"rejectedSpans": 0}, {"rejectedDataPoints": "0"}),
            ({"rejectedSpans": "0"}, {"rejectedDataPoints": 0}),
        ]:
            with self.subTest(traces=traces, metrics=metrics):
                self.server.received.clear()
                self.server.replies = {
                    path: (200, json.dumps({"partialSuccess": partial}).encode())
                    for path, partial in [("/v1/traces", traces), ("/v1/metrics", metrics)]
                }
                with self.service() as port:
                    self.healthy(port)
                self.assertCountEqual([p for p, _, _ in self.server.received], self.server.replies.keys())
                events = [entry["fields"]["event"] for entry in self.logs]
                self.assertNotIn("export_failed", events)
                self.assertNotIn("export_shutdown_incomplete", events)

    def test_collector_failures_are_visible_without_echoing_responses(self):
        for signal, status, body, reason in [
            ("traces", 400, b"private-rejection", "http_status"),
            ("metrics", 204, b"", "invalid_response"),
            ("metrics", 200, b"private-response", "invalid_response"),
            ("metrics", 200, b'{"partialSuccess":{"rejectedDataPoints":-1}}', "invalid_response"),
            ("traces", 200, b'{"partialSuccess":{"rejectedSpans":"private-count"}}', "invalid_response"),
            ("traces", 200, b'{"partialSuccess":{"rejectedSpans":"1","errorMessage":"private-reason"}}', "partial_success"),
            ("metrics", 200, b'{"partialSuccess":{"rejectedDataPoints":1}}', "partial_success"),
        ]:
            with self.subTest(signal=signal, status=status, reason=reason):
                self.server.replies = {f"/v1/{signal}": (status, body)}
                with self.service() as port:
                    self.healthy(port)
                failures = [e["fields"] for e in self.logs if e["fields"].get("event") == "export_failed"]
                self.assertEqual([(e["signal"], e["reason"]) for e in failures], [(signal, reason)])

    def test_outage_after_success(self):
        with self.service() as port:
            self.healthy(port)
            self.assertEqual(self.server.arrivals.get(timeout=4), "/v1/traces")
            self.server.shutdown()
            self.server.server_close()
            self.healthy(port)
        self.assert_shutdown_warning("metrics_failed")

    def test_saturated_queue(self):
        self.server.release.clear()
        with self.service(timeout=10000) as port:
            for _ in range(64):
                self.assertEqual(request(port)[0], 200)
            self.assertEqual(self.server.arrivals.get(timeout=4), "/v1/traces")
            for _ in range(320):
                self.assertEqual(request(port)[0], 200)
            self.healthy(port)
            self.assertEqual(len(self.server.received), 1)
            self.server.release.set()
        spans, metrics = self.signals()
        batch_sizes = [
            sum(len(scope["spans"]) for scope in payload["resourceSpans"][0]["scopeSpans"])
            for path, _, payload in self.server.received if path == "/v1/traces"
        ]
        self.assertGreater(batch_sizes[0], 0)
        self.assertEqual(max(batch_sizes), 64)
        self.assertEqual(len(spans), batch_sizes[0] + 256)
        self.assertEqual(len({span["spanId"] for span in spans}), len(spans))
        points = metrics["http.server.request.duration"]["histogram"]["dataPoints"]
        self.assertEqual(sum(int(p["count"]) for p in points), 386)
        self.assertNotIn("export_shutdown_incomplete", str(self.logs))

    def test_send_timeout_releases_exporter(self):
        self.server.release.clear()
        with self.service() as port:
            for expected in (64, 128):
                for _ in range(64):
                    self.assertEqual(request(port)[0], 200)
                deadline = time.monotonic() + 2
                while True:
                    remaining = max(0, deadline - time.monotonic())
                    self.assertEqual(self.server.arrivals.get(timeout=remaining), "/v1/traces")
                    spans, _ = self.signals()
                    if len(spans) >= expected:
                        break
                self.assertEqual(len(spans), expected)
                self.assertEqual(len({s["spanId"] for s in spans}), expected)
            self.healthy(port)
        failures = [
            entry["fields"]["reason"] for entry in self.logs
            if entry["fields"].get("event") == "export_failed"
            and entry["fields"]["signal"] == "traces"
        ]
        self.assertIn("transport", failures)

    def test_both_signals_share_cleanup(self):
        self.server.release.clear()
        with self.service(timeout=10000) as port:
            self.healthy(port)
            self.assertEqual(self.server.arrivals.get(timeout=4), "/v1/traces")
            self.healthy(port)
        self.assertEqual({p for p, _, _ in self.server.received}, {"/v1/traces", "/v1/metrics"})
        self.assert_shutdown_warning("deadline")
        self.assertLess(self.elapsed, 1.5 + 0.25)
        print(f"blocked export stopped in {self.elapsed:.3f}s (1.5s budget, 250ms tolerance)")


if __name__ == "__main__":
    unittest.main(verbosity=2)
