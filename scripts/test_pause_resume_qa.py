"""Explicit pause/resume integration using real Windows native TLS sessions."""
from __future__ import annotations
import json
from pathlib import Path
import subprocess
import sqlite3
from contextlib import closing
import sys
import tempfile
import threading
import time
from test_beta_discovery import ROOT, request, sha
from test_checkpoint_qa import CHUNK, endpoint, run_pair, fail_pair, latest_offset

SCRIPT=Path(__file__).resolve()

def worker(root,command,pause):
    monitor_error=[]
    accepted=[]
    def monitor():
        deadline=time.monotonic()+25
        while time.monotonic()<deadline:
            try:
                row=request(root,{"op":"transfer_active"})["transfer"]
                if row and row["phase"]==3 and row["can_pause"] and CHUNK<=row["completed_bytes"]<row["total_bytes"]:
                    assert row["recovery_id"]==command["recovery_id"]
                    assert not request(root,{"op":"transfer_pause","id":"0"*32})["pause_requested"]
                    assert not request(root.parent/"other",{"op":"transfer_pause","id":row["id"]})["pause_requested"]
                    if request(root,{"op":"transfer_pause","id":row["id"]})["pause_requested"]:
                        accepted.append(row["id"])
                        return
            except Exception as e:
                monitor_error.append(str(e))
                return
            time.sleep(.001)
    thread=None
    if pause:
        thread=threading.Thread(target=monitor,daemon=True);thread.start()
    try:
        data=request(root,command)
        result={"ok":True,"data":data}
    except Exception as exc:
        result={"ok":False,"error":str(exc)}
    if thread:
        thread.join(1)
        result["pause_ids"]=accepted
        result["monitor_errors"]=monitor_error
    print(json.dumps(result),flush=True)

def start(root,cmd,pause):
    return subprocess.Popen([sys.executable,str(SCRIPT),"--worker",str(root),json.dumps(cmd),"1" if pause else "0"],
                            stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)

def paused_pair(a,b,send,recv,side):
    addr=endpoint();rx=start(b,dict(recv,address=addr),side=="receive");tx=None
    try:
        time.sleep(.5);tx=start(a,dict(send,address=addr),side=="send")
        rout,rerr=rx.communicate(timeout=40);tout,terr=tx.communicate(timeout=40)
        assert rx.returncode==tx.returncode==0,(rerr,terr)
        responses={"send":json.loads(tout),"receive":json.loads(rout)}
        local=responses[side]
        assert not local["ok"] and local["error"]=="Transfer paused",responses
        assert len(local["pause_ids"])==1 and not local["monitor_errors"],local
        assert not responses["receive" if side=="send" else "send"]["ok"],responses
        return local["pause_ids"][0]
    finally:
        for p in (tx,rx):
            if p and p.poll() is None:p.kill();p.wait(timeout=5)

def main():
    with tempfile.TemporaryDirectory(prefix="pause-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);a,b,other=(base/n for n in ("sender","receiver","other"))
        for root in (a,b,other):root.mkdir()
        ai,bi=request(a,{"op":"identity"}),request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        source=a/"pause.bin"
        with source.open("wb") as f:
            for i in range(24):f.write(bytes([i])*CHUNK)
            f.write(b"tail")
        for side in ("receive","send"):
            plan=request(a,{"op":"checkpoint_plan","path":str(source),"name":source.name})
            send=dict(plan,op="checkpoint_send",path=str(source))
            recv=dict(plan,op="checkpoint_receive")
            inspect=dict(plan,op="checkpoint_status")
            resume=dict(plan,op="checkpoint_resume_receive")
            folder=b/"checkpoint-v1"/plan["recovery_id"]
            dest=b/"received"/plan["recovery_id"]/source.name
            try:request(b,inspect)
            except RuntimeError:pass
            else:raise AssertionError("Missing checkpoint was accepted")
            assert not folder.exists()
            # Explicit resume cannot silently create new retained state.
            fail_pair(a,b,send,resume,None)
            assert not folder.exists()
            ident=paused_pair(a,b,send,recv,side)
            owner=a if side=="send" else b
            history=request(owner,{"op":"transfer_history","limit":1})["attempts"][0]
            assert history["id"]==ident and history["state"]=="paused" and history["recovery_id"]==plan["recovery_id"],history
            assert not request(owner,{"op":"transfer_pause","id":ident})["pause_requested"]
            with closing(sqlite3.connect(owner/"transfer-lifecycle-v1.sqlite3")) as db:
                assert db.execute("PRAGMA user_version").fetchone()[0]==1
                assert db.execute("SELECT state FROM transfer_attempt WHERE attempt_id=?",(ident,)).fetchone()[0]=="interrupted"
                assert db.execute("SELECT recovery_id,paused FROM checkpoint_attempt WHERE attempt_id=?",(ident,)).fetchone()==(plan["recovery_id"],1)
            assert not dest.exists()
            ledger=folder/"checkpoint.bin";offset=latest_offset(ledger)
            # Sender may pause before the first receiver commit. A zero offset is
            # valid but receiver pause must retain at least one committed chunk.
            assert 0<=offset<plan["size"]
            if side=="receive":assert offset>=CHUNK
            before=ledger.read_bytes()
            try:request(b,dict(inspect,hash="0"*64))
            except RuntimeError:pass
            else:raise AssertionError("Incorrect descriptor accepted by inspection")
            state=request(b,inspect)
            assert state["verified"] and state["verified_bytes"]==offset and state["remaining_bytes"]==plan["size"]-offset,state
            assert ledger.read_bytes()==before
            tx,rx=run_pair(a,b,send,resume)
            assert tx["ok"] and rx["ok"],(tx,rx)
            assert tx["data"]["resumed_bytes"]==rx["data"]["resumed_bytes"]==offset
            assert sha(source)==sha(dest)
            newest=request(owner,{"op":"transfer_history","limit":2})["attempts"]
            assert newest[0]["state"]=="completed" and newest[0]["recovery_id"]==plan["recovery_id"] and newest[0]["id"]!=ident
            assert newest[1]["id"]==ident and newest[1]["state"]=="paused"
            print(f"PASS {side} pause, durable paused history, verified status, resumed {offset} bytes, exact SHA-256",flush=True)
        print("PASS stale/wrong-root pause rejection and resume-only admission",flush=True)

if __name__=="__main__":
    if len(sys.argv)==5 and sys.argv[1]=="--worker":worker(Path(sys.argv[2]),json.loads(sys.argv[3]),sys.argv[4]=="1")
    else:main()
