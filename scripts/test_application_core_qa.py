"""Native application boundary/lifecycle regression using isolated loopback roots."""
from pathlib import Path
import json
import socket
import sqlite3
from contextlib import closing
import subprocess
import sys
import tempfile
import time
from test_beta_discovery import ROOT, request, sha

DB_NAME = "transfer-lifecycle-v1.sqlite3"


def states(root):
    with closing(sqlite3.connect(root / DB_NAME, timeout=2)) as db:
        return db.execute("SELECT direction,state FROM transfer_attempt ORDER BY id").fetchall()


def endpoint():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return f"127.0.0.1:{sock.getsockname()[1]}"


def worker(root, command):
    return subprocess.Popen(
        [sys.executable, str(ROOT / "scripts/test_beta_discovery.py"), "--worker", str(root), json.dumps(command)],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )


def main():
    with tempfile.TemporaryDirectory(prefix="application-core-", dir=ROOT / "verification") as tmp:
        base = Path(tmp)
        a, b, invalid = (base / name for name in ("sender", "receiver", "invalid"))
        for root in (a, b, invalid):
            root.mkdir()
        try:
            request(invalid, {"op": "identity", "unexpected": True})
        except RuntimeError:
            pass
        else:
            raise AssertionError("Unknown command field accepted")
        assert not list(invalid.iterdir()), "Invalid command mutated application root"
        print("PASS invalid command rejected before filesystem mutation", flush=True)
        ai, bi = request(a, {"op": "identity"}), request(b, {"op": "identity"})
        request(a, {"op": "pair", "card": bi["card"]})
        request(b, {"op": "pair", "card": ai["card"]})
        address = endpoint()
        rx = worker(b, {"op": "receive", "listen": True, "address": address})
        source = a / "source.bin"
        source.write_bytes(b"SendNear application lifecycle" * 1024)
        try:
            time.sleep(0.7)
            result = request(a, {"op": "send", "listen": False, "address": address,
                                 "files": [{"path": str(source), "name": "Nested/payload.bin"}]})
            out, err = rx.communicate(timeout=25)
            assert rx.returncode == 0, err
            received = json.loads(out)
            assert result["count"] == received["count"] == 1
            assert sha(source) == sha(Path(received["directory"]) / "Nested/payload.bin")
            assert states(a) == [("send", "completed")]
            assert states(b) == [("receive", "completed")]
        finally:
            if rx.poll() is None:
                rx.kill()
                rx.wait(timeout=5)
        print("PASS actual TLS transfer persisted both completed outcomes", flush=True)
        # Kill an isolated receiving worker after it has acquired the DB lock
        # and begun listening. No user file or external peer is involved.
        address = endpoint()
        rx = worker(b, {"op": "receive", "listen": True, "address": address})
        try:
            time.sleep(1.5)
            assert rx.poll() is None, "Worker did not enter pending receive"
        finally:
            if rx.poll() is None:
                rx.kill()
                rx.wait(timeout=5)
        assert states(b)[-1] == ("receive", "running"), "No durable abandoned attempt"
        try:
            request(b, {"op": "receive", "listen": False, "address": endpoint()})
        except RuntimeError:
            pass
        else:
            raise AssertionError("Unreachable peer accepted")
        assert states(b) == [("receive", "completed"), ("receive", "interrupted"), ("receive", "failed")]
        print("PASS killed process recovered as interrupted; failed connection recorded", flush=True)


if __name__ == "__main__":
    main()
