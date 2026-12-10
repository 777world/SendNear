"""Verify v1 interoperability between two locally built Windows engine DLLs."""
from __future__ import annotations

import argparse
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import TypedDict

import test_beta_discovery as native


class Source(TypedDict):
    name: str
    path: str


def call(dll: Path, root: Path, request: dict[str, object]) -> dict[str, object]:
    """Use the existing, verified native request ABI in this isolated process."""
    native.DLL = dll
    result: object = native.request(root, request)
    if not isinstance(result, dict):
        raise RuntimeError("Unexpected native response")
    return result


def worker(dll: Path, root: Path, raw: str) -> None:
    request = json.loads(raw)
    if not isinstance(request, dict):
        raise ValueError("Expected request object")
    print(json.dumps(call(dll, root, request)), flush=True)


def trial(sender: Path, receiver: Path, label: str) -> None:
    with tempfile.TemporaryDirectory(prefix="manifest-interop-", dir=native.ROOT / "verification") as tmp:
        root = Path(tmp)
        tx, rx = root / "sender", root / "receiver"
        tx.mkdir()
        rx.mkdir()
        a = call(sender, tx, {"op": "identity"})
        b = call(receiver, rx, {"op": "identity"})
        call(sender, tx, {"op": "pair", "card": b["card"]})
        call(receiver, rx, {"op": "pair", "card": a["card"]})
        fixtures = [
            ("Folder/empty.txt", b""),
            ("Folder/Nested/payload.bin", bytes(range(256)) * 1025),
            ("Readme.txt", b"SendNear v1 compatibility"),
        ]
        files: list[Source] = []
        for i, (name, payload) in enumerate(fixtures):
            source = tx / str(i)
            source.write_bytes(payload)
            files.append({"name": name, "path": str(source)})
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            address = f"127.0.0.1:{sock.getsockname()[1]}"

        def launch(dll: Path, app_root: Path, request: dict[str, object]) -> subprocess.Popen[str]:
            return subprocess.Popen(
                [sys.executable, str(Path(__file__).resolve()), "--worker",
                 str(dll), str(app_root), json.dumps(request)],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )

        processes: list[subprocess.Popen[str]] = []
        try:
            receiving = launch(receiver, rx, {"op": "receive", "listen": True, "address": address})
            processes.append(receiving)
            time.sleep(0.7)
            sending = launch(sender, tx, {"op": "send", "listen": False, "address": address, "files": files})
            processes.append(sending)
            results: list[dict[str, object]] = []
            for process in (sending, receiving):
                out, err = process.communicate(timeout=25)
                if process.returncode != 0:
                    raise RuntimeError(f"Interop worker failed: {err or out}")
                value = json.loads(out)
                if not isinstance(value, dict) or value.get("count") != len(files):
                    raise RuntimeError("Interop file count mismatch")
                results.append(value)
            destination = results[1].get("directory")
            if not isinstance(destination, str):
                raise RuntimeError("Missing receive directory")
            directory = Path(destination).resolve()
            if not directory.is_relative_to(rx.resolve()):
                raise RuntimeError("Unexpected receive directory")
            for source in files:
                if native.sha(directory / source["name"]) != native.sha(Path(source["path"])):
                    raise RuntimeError("Independent SHA-256 mismatch")
            print(f"PASS {label}: 3 files, nested paths, empty file, independent SHA-256", flush=True)
        finally:
            for process in processes:
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)


def main() -> None:
    if len(sys.argv) == 5 and sys.argv[1] == "--worker":
        worker(Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4])
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--old", type=Path, required=True, help="Previously verified engine DLL")
    parser.add_argument("--new", type=Path, required=True, help="Current engine DLL")
    args = parser.parse_args()
    old, new = args.old.resolve(strict=True), args.new.resolve(strict=True)
    if old == new or native.sha(old) == native.sha(new):
        parser.error("Use two distinct engine builds")
    trial(old, new, "previous -> modernized")
    trial(new, old, "modernized -> previous")


if __name__ == "__main__":
    main()
