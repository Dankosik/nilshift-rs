import json
import os
import subprocess
import time
from contextlib import suppress
from pathlib import Path

WAIT = 5


def build(target_dir: Path, package: str, *flags: str) -> Path:
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
    )
    artifacts = subprocess.check_output(
        [
            "cargo",
            "build",
            "--locked",
            "-p",
            package,
            "--target-dir",
            target_dir,
            "--message-format=json-render-diagnostics",
            *flags,
        ],
        env=dict(
            os.environ, CARGO_BUILD_BUILD_DIR=json.loads(metadata)["build_directory"]
        ),
    )
    (binary,) = [
        event["executable"]
        for event in map(json.loads, artifacts.splitlines())
        if event.get("executable") and event["target"]["name"] == package
    ]
    executable = Path(binary)
    if not executable.is_relative_to(target_dir):
        raise AssertionError(
            f"expected a private build in {target_dir}, got {executable}"
        )
    return executable


def wait_for_output(child: subprocess.Popen, path: Path, marker: bytes) -> bytes:
    end = time.monotonic() + WAIT
    while marker not in (output := path.read_bytes()):
        if child.poll() is not None or time.monotonic() >= end:
            raise AssertionError(
                f"missing {marker!r} in {path.name}, exit {child.returncode}"
            )
        with suppress(subprocess.TimeoutExpired):
            child.wait(timeout=0.005)
    return output


def started_port(child: subprocess.Popen, path: Path) -> int:
    output = wait_for_output(child, path, b"\n")
    fields = json.loads(output.splitlines()[0])["fields"]
    if fields["event"] != "started":
        raise AssertionError(f"expected started event, got {fields!r}")
    return fields["port"]
