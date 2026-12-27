import subprocess
from pathlib import Path


def _issue(directory: Path, name: str, *args: str) -> None:
    subprocess.run(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-noenc",
            "-days",
            "1",
            "-subj",
            f"/CN={name}",
            "-keyout",
            f"{name}.key",
            "-out",
            f"{name}.pem",
            "-addext",
            "subjectKeyIdentifier=hash",
            *args,
        ],
        cwd=directory,
        check=True,
        timeout=5,
    )


def issue_ca(directory: Path, name: str) -> None:
    _issue(
        directory,
        name,
        "-addext",
        "basicConstraints=critical,CA:TRUE",
        "-addext",
        "keyUsage=critical,keyCertSign,cRLSign",
    )


def issue_identity(directory: Path, *, ca: str, server: str) -> None:
    issue_ca(directory, ca)
    _issue(
        directory,
        server,
        "-CA",
        f"{ca}.pem",
        "-CAkey",
        f"{ca}.key",
        "-addext",
        "basicConstraints=critical,CA:FALSE",
        "-addext",
        "keyUsage=critical,digitalSignature",
        "-addext",
        "extendedKeyUsage=serverAuth",
        "-addext",
        "subjectAltName=IP:127.0.0.1",
        "-addext",
        "authorityKeyIdentifier=keyid:always",
    )
