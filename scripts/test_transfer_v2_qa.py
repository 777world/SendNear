"""Transfer V2: real native ABI, migration, scoped cancellation and stale IDs."""
from __future__ import annotations

import socket
import sqlite3
import tempfile
import threading
import time
from contextlib import closing
from pathlib import Path

from test_beta_discovery import ROOT, request

DB = "transfer-lifecycle-v1.sqlite3"


def free_address() -> str:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return f"127.0.0.1:{sock.getsockname()[1]}"


def start_waiting(root: Path) -> tuple[threading.Thread, list[str], str]:
    errors: list[str] = []
    address = free_address()

    def receive() -> None:
        try:
            request(root, {"op": "receive", "listen": True, "address": address})
        except RuntimeError as exc:
            errors.append(str(exc))

    thread = threading.Thread(target=receive, daemon=True)
    thread.start()
    try:
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and thread.is_alive():
            transfer = request(root, {"op": "transfer_active"})["transfer"]
            if transfer is not None:
                return thread, errors, transfer["id"]
            time.sleep(.03)
        raise AssertionError(f"Transfer did not become active: {errors}")
    except BaseException:
        # Legacy cancellation is restricted to this isolated test process.
        from test_beta_discovery import DLL
        import ctypes
        ctypes.CDLL(str(DLL)).sendnear_cancel()
        thread.join(5)
        raise


def cancel_and_join(root: Path, thread: threading.Thread, errors: list[str], identity: str) -> None:
    assert request(root, {"op": "transfer_cancel", "id": identity})["cancel_requested"]
    thread.join(10)
    assert not thread.is_alive(), "Cancellation did not release transfer owner"
    assert errors == ["Transfer cancelled"], errors
    assert request(root, {"op": "transfer_active"})["transfer"] is None


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="transfer-v2-", dir=ROOT / "verification") as tmp:
        base = Path(tmp)
        root, other = base / "owner", base / "other"
        root.mkdir()
        other.mkdir()
        assert request(other, {"op": "transfer_history", "limit": 1})["attempts"] == []
        assert not list(other.iterdir()), "Read created files"
        # Reproduce the exact previous schema, including an interrupted candidate.
        with closing(sqlite3.connect(root / DB)) as db:
            db.executescript("""
                CREATE TABLE transfer_attempt(
                    id INTEGER PRIMARY KEY, direction TEXT NOT NULL CHECK(direction IN ('send','receive')),
                    state TEXT NOT NULL CHECK(state IN ('running','completed','failed','cancelled','interrupted')),
                    started INTEGER NOT NULL, finished INTEGER);
                INSERT INTO transfer_attempt(direction,state,started,finished) VALUES('send','completed',1,2);
                INSERT INTO transfer_attempt(direction,state,started) VALUES('receive','running',3);
            """)
        request(root, {"op": "identity"})
        # Pair with a distinct identity so a real receive listener can be started.
        peer = request(other, {"op": "identity"})
        request(root, {"op": "pair", "card": peer["card"]})
        first, errors, old = start_waiting(root)
        try:
            assert len(old) == 32 and all(c in "0123456789abcdef" for c in old)
            assert request(other, {"op": "transfer_active"})["transfer"] is None
            assert not request(other, {"op": "transfer_cancel", "id": old})["cancel_requested"]
            assert not request(root, {"op": "transfer_cancel", "id": "0" * 32})["cancel_requested"]
        finally:
            cancel_and_join(root, first, errors, old)
        history = request(root, {"op": "transfer_history", "limit": 10})["attempts"]
        assert [row["state"] for row in history] == ["cancelled", "interrupted", "completed"], history
        assert history[0]["id"] == old
        assert len({row["id"] for row in history}) == 3
        second, errors, new = start_waiting(root)
        try:
            assert new != old
            assert not request(root, {"op": "transfer_cancel", "id": old})["cancel_requested"]
            assert request(root, {"op": "transfer_active"})["transfer"]["id"] == new
        finally:
            cancel_and_join(root, second, errors, new)
        updated = request(root, {"op": "transfer_history", "limit": 4})["attempts"]
        assert updated[0]["id"] == new and updated[1:] == history, updated
        assert request(root, {"op": "transfer_history", "limit": 1})["attempts"] == [updated[0]]
        # The preceding app schema omitted attempt_id on insert. Verify a
        # rollback-compatible write receives its own stable identity.
        with closing(sqlite3.connect(root / DB)) as db:
            db.execute("INSERT INTO transfer_attempt(direction,state,started,finished) VALUES('send','failed',4,5)")
            db.commit()
        legacy = request(root, {"op": "transfer_history", "limit": 5})["attempts"]
        assert legacy[0]["state"] == "failed" and len(legacy[0]["id"]) == 32
        assert legacy[1:] == updated and legacy[0]["id"] not in {row["id"] for row in updated}
        print("PASS rollback-compatible legacy record assigned unique ID", flush=True)
        for bad in [{"op": "transfer_cancel", "id": "ABC"}, {"op": "transfer_history", "limit": 101}]:
            try:
                request(root, bad)
            except RuntimeError:
                pass
            else:
                raise AssertionError(f"Invalid command accepted: {bad}")
        print("PASS journal migration preserves rows and stable IDs", flush=True)
        print("PASS wrong-root and stale-ID cancellation rejected", flush=True)
        print("PASS targeted cancellation persists exact attempt and bounded history", flush=True)


if __name__ == "__main__":
    main()
