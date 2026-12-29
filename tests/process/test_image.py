import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from certificates import issue_identity

ROOT = Path(__file__).resolve().parents[2]
CONFIG = ROOT / "examples/standalone/config"


def docker(*args, timeout=15):
    return subprocess.check_output(["docker", *args], cwd=ROOT, timeout=timeout, text=True).strip()


class ImageTests(unittest.TestCase):
    def test_release_profiles(self):
        for features in ("", "tls", "tls,otlp"):
            with self.subTest(features=features), tempfile.TemporaryDirectory() as directory:
                self.exercise(features, Path(directory).resolve())

    def exercise(self, features, folder):
        image = docker(
            "build",
            "-q",
            "-f",
            "dev/Dockerfile",
            "--build-arg",
            "PACKAGE=standalone",
            "--build-arg",
            f"FEATURES={features}",
            ".",
            timeout=1200,
        )
        platform = docker("image", "inspect", "-f", "{{.Os}}/{{.Architecture}}", image)
        print(f"{platform} standalone {features or 'minimal'} {image}", flush=True)
        mount = folder / "runtime"
        mount.mkdir()
        mount.chmod(0o755)
        config = (CONFIG / ("https.toml" if features else "loopback.toml")).read_text()
        config = config.replace("max_in_flight = 32", "max_in_flight = 1")
        if features:
            issue_identity(folder, ca="root", server="sensitive-server")
            (folder / "root.pem").chmod(0o444)
            shutil.copyfile(folder / "sensitive-server.pem", mount / "server.pem")
        if "otlp" in features:
            shutil.copyfile(folder / "root.pem", mount / "collector-ca.pem")
            config += """
[telemetry.otlp]
endpoint = "https://127.0.0.1:4318"
ca_file = "/run/nilshift/collector-ca.pem"
export_timeout_ms = 500
"""
        (mount / "service.toml").write_text(config)
        for path in mount.iterdir():
            path.chmod(0o444)
        run = (
            "run",
            "-d",
            "--network=none",
            "--read-only",
            "--cap-drop=ALL",
            "-v",
            f"{mount}:/run/nilshift:ro",
            image,
            "--config",
            "/run/nilshift/service.toml",
        )
        if features:
            failed = docker(*run)
            self.addCleanup(docker, "rm", "-f", failed)
            self.assertEqual(docker("wait", failed), "1")
            event = self.logs(failed)
            self.assertEqual(event["event"], "startup_failed")
            self.assertEqual(event["class"], "open_failed")
            self.assertEqual(event["field"], "transport.private_key_file")
            shutil.copyfile(folder / "sensitive-server.key", mount / "key.pem")
            (mount / "key.pem").chmod(0o444)
        service = docker(*run)
        self.addCleanup(docker, "rm", "-f", service)
        trust = ["-v", f"{folder}/root.pem:/root.pem:ro"] if features else []
        client = Path(__file__).with_name("image_client.py")
        subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--read-only",
                "--cap-drop=ALL",
                "--user=65532:65532",
                f"--network=container:{service}",
                f"--pid=container:{service}",
                "-v",
                f"{client}:/client.py:ro",
                *trust,
                "python:3.13-slim-trixie",
                "python",
                "/client.py",
                features or "http",
            ],
            check=True,
            timeout=90,
        )
        self.assertEqual(docker("wait", service, timeout=4), "0")
        stopped = self.logs(service)
        self.assertEqual(stopped["event"], "stopped")
        self.assertEqual(stopped["outcome"], "drained")

    def logs(self, container):
        lines = subprocess.check_output(
            ["docker", "logs", container], stderr=subprocess.STDOUT, timeout=10
        ).splitlines()
        return json.loads(lines[-1])["fields"]


if __name__ == "__main__":
    unittest.main(verbosity=2)
