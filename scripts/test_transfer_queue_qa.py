"""Durable FIFO queue integration through the native ABI, using isolated roots."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
from test_beta_discovery import ROOT, request, sha

DB = "transfer-queue-v1.sqlite3"


def rejected(root, command, expected=None):
    try:
        request(root, command)
    except RuntimeError as exc:
        if expected:
            assert expected in str(exc), str(exc)
        return
    raise AssertionError("Invalid operation accepted")


def wrap(op, req, identity=None):
    result = {"op": op, "request_json": json.dumps(req)}
    if identity is not None:
        result["id"] = identity
    return result


def status(root, identity):
    return next(row["state"] for row in request(root, {"op": "queue_list"})["jobs"] if row["id"] == identity)


def offer(root, card, name, address="127.0.0.1:45843"):
    source = root / name
    source.write_bytes(b"SendNear isolated queue" * 1024)
    return {"op": "offer_send", "card": card, "address": address, "name": "Queue QA",
            "session": "a" * 32, "direct": True,
            "files": [{"path": str(source), "name": name}]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true", help="Use a synthetic receiver on the attached local PC")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="queue-v2-", dir=ROOT / "verification") as tmp:
        base = Path(tmp)
        a, b, other = (base / n for n in ("a", "b", "other"))
        for root in (a, b, other):
            root.mkdir()
        assert request(a, {"op": "queue_list"}) == {"jobs": [], "capacity": 32}
        assert not list(a.iterdir())
        request(a, {"op": "identity"})
        card = request(b, {"op": "identity"})["card"]
        one, two = offer(a, card, "a.bin"), offer(a, card, "b.bin")
        # Non-send and invalid pinned identities cannot enter the queue.
        rejected(a, wrap("queue_enqueue", {"op": "identity"}))
        rejected(a, wrap("queue_enqueue", dict(one, card="not-a-card")))
        assert not (a / DB).exists()
        j1 = request(a, wrap("queue_enqueue", one))["id"]
        j2 = request(a, wrap("queue_enqueue", two))["id"]
        rejected(a, wrap("queue_enqueue", dict(one, session="b" * 32)), "already queued")
        rejected(a, wrap("queue_run", two, j2), "not next")
        rejected(a, wrap("queue_run", two, j1), "selection changed")
        assert not request(other, {"op": "queue_cancel", "id": j1})["cancelled"]
        assert request(a, {"op": "queue_cancel", "id": j1})["cancelled"]
        assert not request(a, {"op": "queue_cancel", "id": j1})["cancelled"]
        # A real dispatch reaches the unchanged transport, which rejects loopback
        # offers by policy. Its terminal state and attempt ID must be durable.
        rejected(a, wrap("queue_run", two, j2), "local network")
        assert status(a, j2) == "failed"
        assert request(a, {"op": "transfer_history", "limit": 1})["attempts"][0]["id"] == j2
        assert status(a, j1) == "cancelled"
        print("PASS FIFO, duplicate/selection rejection, cancellation, native dispatch and linked outcome", flush=True)
        # Persisted state is visible in a completely separate native process.
        raw = subprocess.check_output([sys.executable, str(ROOT / "scripts/test_beta_discovery.py"),
                                       "--worker", str(a), json.dumps({"op": "queue_list"})], text=True)
        assert [x["id"] for x in json.loads(raw)["jobs"]] == [j1, j2]
        print("PASS queue visible after process restart; no raw paths or peer cards stored", flush=True)
        with closing(sqlite3.connect(a / DB)) as db:
            rows = db.execute("SELECT intent FROM queued_transfer").fetchall()
            assert all(len(row[0]) == 64 and all(c in "0123456789abcdef" for c in row[0]) for row in rows)
        if args.live:
            live_transfer(a, b, card)
        # Simulate a crash between queue claim and lifecycle begin. The next
        # explicit recovery may mark it interrupted, but must not retry it.
        crash = request(a, wrap("queue_enqueue", offer(a, card, "crash.bin")))["id"]
        with closing(sqlite3.connect(a / DB)) as db:
            db.execute("UPDATE queued_transfer SET state='running' WHERE id=?", (crash,))
            db.commit()
        assert request(a, {"op": "queue_recover"})["interrupted"] == 1
        assert status(a, crash) == "interrupted"
        # Simulate successful lifecycle commit followed by interrupted queue
        # bookkeeping; recover from authoritative terminal state, never resend.
        with closing(sqlite3.connect(a / DB)) as db:
            db.execute("UPDATE queued_transfer SET state='running' WHERE id=?", (j2,))
            db.commit()
        assert request(a, {"op": "queue_recover"})["reconciled"] == 1
        assert status(a, j2) == "failed"
        print("PASS explicit crash reconciliation preserves known outcomes; no automatic replay", flush=True)
        ids = [request(a, wrap("queue_enqueue", offer(a, card, f"limit-{i}.bin")))["id"] for i in range(32)]
        rejected(a, wrap("queue_enqueue", offer(a, card, "overflow.bin")), "full")
        assert request(a, {"op": "queue_cancel", "id": ids[-1]})["cancelled"]
        request(a, wrap("queue_enqueue", offer(a, card, "replacement.bin")))
        print("PASS bounded admission (32), backpressure and capacity reclamation", flush=True)


def live_transfer(a, b, card):
    addresses = request(b, {"op": "local_addresses"})["addresses"]
    if not addresses:
        raise RuntimeError("No attached private address available")
    host = addresses[0]
    with socket.socket() as temp:
        temp.bind((host, 0))
        port = temp.getsockname()[1]
    req = offer(a, card, "live.bin", f"{host}:{port}")
    prepared = request(a, {"op": "offer_prepare", "card": card, "files": req["files"]})
    req["session"] = prepared["session"]
    job = request(a, wrap("queue_enqueue", req))["id"]
    request(b, {"op": "presence_start", "name": "SendNear isolated queue QA", "port": port})
    proc = None
    try:
        proc = subprocess.Popen([sys.executable, str(ROOT / "scripts/test_beta_discovery.py"),
                                  "--worker", str(a), json.dumps(wrap("queue_run", req, job))],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        deadline = time.monotonic() + 12
        found = None
        while time.monotonic() < deadline and proc.poll() is None:
            found = next((x for x in request(b, {"op": "offer_inbox"})["offers"]
                          if x["session"] == req["session"]), None)
            if found:
                break
            time.sleep(.08)
        if not found:
            raise RuntimeError("No authenticated pending offer from queue")
        assert not (b / "received").exists()
        assert status(a, job) == "running"
        rejected(a, {"op": "queue_recover"}, "journal unavailable")
        # A different job can enter while the first is awaiting approval.
        waiting = request(a, wrap("queue_enqueue", offer(a, card, "while-active.bin")))["id"]
        assert request(a, {"op": "queue_cancel", "id": waiting})["cancelled"]
        result = request(b, {"op": "offer_accept", "offer": found})
        out, err = proc.communicate(timeout=25)
        assert proc.returncode == 0, err
        sent = json.loads(out)
        assert sent["transfer_id"] == job and sent["count"] == result["count"] == 1
        assert sha(Path(result["directory"]) / "live.bin") == sha(a / "live.bin")
        assert status(a, job) == "completed"
        print("PASS queued certificate-bound TLS send, explicit consent, live admission, owner exclusion and SHA-256", flush=True)
        # A completed lifecycle row is authoritative even if the queue update
        # was interrupted. Reconcile it without re-sending any bytes.
        with closing(sqlite3.connect(a / DB)) as db:
            db.execute("UPDATE queued_transfer SET state='running',finished=NULL WHERE id=?", (job,))
            db.commit()
        assert request(a, {"op": "queue_recover"})["reconciled"] == 1
        assert status(a, job) == "completed"
        # Kill an actual owner while it waits for the synthetic receiver's consent.
        crash_req = offer(a, card, "live-crash.bin", f"{host}:{port}")
        crash_req["session"] = request(a, {"op": "offer_prepare", "card": card, "files": crash_req["files"]})["session"]
        crash_job = request(a, wrap("queue_enqueue", crash_req))["id"]
        proc = subprocess.Popen([sys.executable, str(ROOT / "scripts/test_beta_discovery.py"),
                                  "--worker", str(a), json.dumps(wrap("queue_run", crash_req, crash_job))],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        deadline = time.monotonic() + 12
        pending = None
        while time.monotonic() < deadline and proc.poll() is None:
            pending = next((x for x in request(b, {"op": "offer_inbox"})["offers"]
                            if x["session"] == crash_req["session"]), None)
            if pending:
                break
            time.sleep(.08)
        assert pending is not None, "Crash test never reached consent boundary"
        assert status(a, crash_job) == "running"
        rejected(a, {"op": "queue_recover"}, "journal unavailable")
        proc.kill()
        proc.wait(timeout=5)
        assert request(a, {"op": "queue_recover"})["interrupted"] == 1
        assert status(a, crash_job) == "interrupted"
        assert not any((b / "received").rglob("live-crash.bin"))
        request(b, {"op": "offer_decline", "offer": pending})
        print("PASS actual queued owner killed during consent; safe recovery without file publication or replay", flush=True)
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
        request(b, {"op": "presence_stop"})


if __name__ == "__main__":
    main()
