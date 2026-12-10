"""Windows native checkpoint QA: actual TLS, process death and retained-byte recovery."""
from __future__ import annotations
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
from test_beta_discovery import ROOT, request, sha

CHUNK = 4 * 1024 * 1024
RECORD = 112
SCRIPT = Path(__file__).resolve()

def endpoint():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return f"127.0.0.1:{sock.getsockname()[1]}"

def worker(root, command, interrupt):
    if interrupt:
        def monitor():
            deadline = time.monotonic() + 25
            while time.monotonic() < deadline:
                try:
                    row = request(root, {"op":"transfer_active"})["transfer"]
                    if row and row["phase"] == 3 and CHUNK <= row["completed_bytes"] < row["total_bytes"]:
                        # Kill the whole native process after a durable checkpoint.
                        os._exit(77)
                except RuntimeError:
                    pass
                time.sleep(.001)
        threading.Thread(target=monitor, daemon=True).start()
    try:
        data = request(root, command)
        print(json.dumps({"ok": True, "data": data}), flush=True)
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}), flush=True)

def spawn(root, cmd, interrupt=False):
    return subprocess.Popen([sys.executable, str(SCRIPT), "--worker", str(root),
                             json.dumps(cmd), "1" if interrupt else "0"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

def run_pair(a, b, sender, receiver, interrupt=False):
    addr = endpoint()
    rx = spawn(b, dict(receiver, address=addr), interrupt)
    tx = None
    try:
        time.sleep(.5)
        tx = spawn(a, dict(sender, address=addr))
        rout, rerr = rx.communicate(timeout=35)
        tout, terr = tx.communicate(timeout=35)
        if interrupt:
            assert rx.returncode == 77, (rx.returncode, rout, rerr)
            assert tx.returncode == 0, terr
            assert not json.loads(tout)["ok"], tout
            return None, None
        assert rx.returncode == tx.returncode == 0, (rerr, terr)
        return json.loads(tout), json.loads(rout)
    finally:
        for proc in (tx, rx):
            if proc is not None and proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)

def fail_pair(a, b, sender, receiver, expected):
    tx, rx = run_pair(a, b, sender, receiver)
    assert not tx["ok"] and not rx["ok"], (tx, rx)
    if expected:
        assert expected.lower() in rx["error"].lower(), rx

def latest_offset(ledger):
    blob = ledger.read_bytes()
    assert len(blob) == 2 * RECORD
    offsets = [int.from_bytes(blob[i+40:i+48], "big") for i in (0, RECORD)
               if blob[i:i+8] == b"SNCP0001"]
    return max(offsets)

def main():
    with tempfile.TemporaryDirectory(prefix="checkpoint-qa-", dir=ROOT/"verification") as tmp:
        base = Path(tmp)
        a, b, other = (base/n for n in ("sender","receiver","untrusted"))
        for p in (a,b,other): p.mkdir()
        ai,bi = request(a,{"op":"identity"}),request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]})
        request(b,{"op":"pair","card":ai["card"]})
        request(other,{"op":"identity"})
        request(other,{"op":"pair","card":bi["card"]})
        src = a/"payload.bin"
        # 64 MiB + a non-aligned tail ensures several actual durable writes.
        with src.open("wb") as f:
            for i in range(16): f.write(bytes([i])*CHUNK)
            f.write(b"checkpoint-tail")
        plan = request(a,{"op":"checkpoint_plan","path":str(src),"name":src.name})
        send = dict(plan,op="checkpoint_send",path=str(src))
        recv = dict(plan,op="checkpoint_receive")
        folder = b/"checkpoint-v1"/plan["recovery_id"]
        stage = folder/"payload.partial"
        ledger = folder/"checkpoint.bin"
        dest = b/"received"/plan["recovery_id"]/src.name
        # Wrong metadata and untrusted certificates must not create retained data.
        fail_pair(a,b,send,dict(recv,name="mismatch.bin"),"descriptor mismatch")
        assert not folder.exists()
        fail_pair(other,b,send,recv,None)
        assert not folder.exists()
        print("PASS mutually pinned TLS and exact descriptor checked before storage",flush=True)
        run_pair(a,b,send,recv,interrupt=True)
        offset = latest_offset(ledger)
        assert CHUNK <= offset < plan["size"] and offset % CHUNK == 0, offset
        assert stage.stat().st_size >= offset and not dest.exists()
        print(f"PASS receiver process terminated after durable checkpoint: {offset} bytes",flush=True)
        original_ledger = ledger.read_bytes()
        with stage.open("r+b") as f:
            original=f.read(1); f.seek(0); f.write(bytes([original[0]^1]))
        corrupted_sha=sha(stage)
        fail_pair(a,b,send,recv,"prefix corrupted")
        assert not dest.exists() and ledger.read_bytes()==original_ledger and sha(stage)==corrupted_sha
        with stage.open("r+b") as f:
            f.seek(0); f.write(original)
        # A local hard link would create an unsafe alias to the retained payload.
        alias=folder/"alias.bin"
        os.link(stage,alias)
        fail_pair(a,b,send,recv,"unsafe checkpoint file identity")
        assert alias.exists() and stage.exists() and ledger.read_bytes()==original_ledger
        alias.unlink()
        # Replacing the stage with identical bytes must still fail its file-ID binding.
        retained=folder/"retained.bin"
        stage.rename(retained)
        import shutil
        shutil.copyfile(retained,stage)
        fail_pair(a,b,send,recv,"file identity")
        assert ledger.read_bytes()==original_ledger
        stage.unlink()
        retained.rename(stage)
        print("PASS corrupt prefix, hard-link alias and replaced file rejected without mutation",flush=True)
        # Simulate a crash after payload write but before checkpoint commit.
        with stage.open("r+b") as f:
            f.truncate(offset)
            f.seek(offset);f.write(b"uncommitted-tail")
        tx,rx=run_pair(a,b,send,recv)
        assert tx["ok"] and rx["ok"],(tx,rx)
        for answer in (tx,rx):
            d=answer["data"]
            assert d["resumed_bytes"]==offset and d["transmitted_bytes"]==plan["size"]-offset,d
        assert sha(dest)==sha(src) and not stage.exists()
        print(f"PASS resumed exactly {offset} retained bytes; sent only {plan['size']-offset} new bytes; SHA-256 identical",flush=True)
        before=sha(dest)
        fail_pair(a,b,send,recv,"destination already exists")
        assert sha(dest)==before and not stage.exists()
        # Zero-byte files still receive full digest acknowledgement.
        empty=a/"empty.bin";empty.touch()
        plan2=request(a,{"op":"checkpoint_plan","path":str(empty),"name":empty.name})
        tx,rx=run_pair(a,b,dict(plan2,op="checkpoint_send",path=str(empty)),dict(plan2,op="checkpoint_receive"))
        assert tx["ok"] and rx["ok"],(tx,rx)
        assert (b/"received"/plan2["recovery_id"]/empty.name).stat().st_size==0
        print("PASS no-overwrite/no-replay and empty file publication",flush=True)

if __name__=="__main__":
    if len(sys.argv)==5 and sys.argv[1]=="--worker":
        worker(Path(sys.argv[2]),json.loads(sys.argv[3]),sys.argv[4]=="1")
    else:
        main()
