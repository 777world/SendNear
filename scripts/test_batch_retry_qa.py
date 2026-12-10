"""Per-file batch retry against real checkpoint TLS, isolated local roots."""
from __future__ import annotations
import json
from pathlib import Path
import socket
import tempfile
import time
from test_beta_discovery import ROOT, request, sha
from test_checkpoint_qa import CHUNK,endpoint,spawn
from test_reconnect_qa import DropProxy,response

def reject(root,cmd,contains=None):
    try:request(root,cmd)
    except RuntimeError as e:
        if contains:assert contains in str(e),str(e)
    else:raise AssertionError("Invalid request accepted")

def wrap(batch,cmd):
    return {"op":"batch_file_run","id":batch,"request_json":json.dumps(cmd)}

def file_state(root,batch,plan):
    return next(x for x in request(root,{"op":"batch_status","id":batch})["files"] if x["recovery_id"]==plan["recovery_id"])

def transfer(a,b,ba,bb,source,plan,drop=False,resume=False,interrupt=False):
    addr=endpoint()
    proxy=DropProxy(("127.0.0.1",int(addr.rsplit(":",1)[1]))) if drop else None
    send=dict(plan,op="checkpoint_send",address=proxy.address if proxy else addr,path=str(source))
    recv=dict(plan,op="checkpoint_resume_receive" if resume else "checkpoint_receive",address=addr)
    rx=spawn(b,wrap(bb,recv),interrupt);tx=None
    try:
        time.sleep(.5);tx=spawn(a,wrap(ba,send))
        if interrupt:
            rout,rerr=rx.communicate(timeout=40)
            assert rx.returncode==77,(rout,rerr)
            assert not response(tx)["ok"]
            return
        sender=response(tx);receiver=response(rx)
        if drop:
            assert proxy.dropped and not proxy.error,proxy.error
            assert not sender["ok"] and not receiver["ok"],(sender,receiver)
        else:
            assert sender["ok"] and receiver["ok"],(sender,receiver)
        return sender,receiver
    finally:
        for p in (tx,rx):
            if p and p.poll() is None:p.kill();p.wait(timeout=5)
        if proxy:proxy.close()

def main():
    with tempfile.TemporaryDirectory(prefix="batch-retry-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);a,b,other=(base/n for n in ("sender","receiver","other"))
        for root in (a,b,other):root.mkdir()
        ai,bi,oi=[request(root,{"op":"identity"}) for root in (a,b,other)]
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        sources=[a/"first.bin",a/"second.bin",a/"budget.bin",a/"crash.bin"]
        sources[0].write_bytes(b"already completed")
        sources[2].write_bytes(b"retry budget")
        for source in (sources[1],sources[3]):
            with source.open("wb") as f:
                for i in range(16):f.write(bytes([i])*CHUNK)
                f.write(b"tail")
        plans=[request(a,{"op":"checkpoint_plan","path":str(f),"name":f.name}) for f in sources]
        reject(a,{"op":"batch_create","direction":"send","files":[plans[0],plans[0]]})
        reject(a,{"op":"batch_create","direction":"send","files":[plans[0],dict(plans[1],name=plans[0]["name"].upper())]})
        ba=request(a,{"op":"batch_create","direction":"send","files":plans})["batch_id"]
        bb=request(b,{"op":"batch_create","direction":"receive","files":plans})["batch_id"]
        reject(a,{"op":"batch_create","direction":"send","files":[plans[0]]},"already belongs")
        reject(other,{"op":"batch_status","id":ba})
        p=plans[0]
        cmd=dict(p,op="checkpoint_send",address=endpoint(),path=str(sources[0]))
        reject(a,cmd,"Registered recovery")
        reject(a,wrap(ba,dict(cmd,name="different.bin")),"not eligible")
        # Pairing changes cannot redirect registered file intent.
        request(a,{"op":"forget"})
        request(a,{"op":"pair","card":oi["card"]})
        reject(a,wrap(ba,cmd),"not eligible")
        request(a,{"op":"forget"})
        request(a,{"op":"pair","card":bi["card"]})
        assert file_state(a,ba,p)["attempts"]==0
        print("PASS batch admission, distinct file names/IDs, root and peer binding, no standalone bypass",flush=True)
        transfer(a,b,ba,bb,sources[0],plans[0])
        first=b/"received"/p["recovery_id"]/sources[0].name
        assert sha(first)==sha(sources[0])
        mtime=first.stat().st_mtime_ns
        before=file_state(a,ba,p)
        assert before["state"]=="completed" and before["attempts"]==1 and not before["retry_eligible"]
        reject(a,wrap(ba,cmd),"not eligible")
        p2=plans[1]
        transfer(a,b,ba,bb,sources[1],p2,drop=True)
        for root,batch in ((a,ba),(b,bb)):
            state=file_state(root,batch,p2)
            assert state["state"]=="failed" and state["attempts"]==1 and state["retry_eligible"] and state["reason"]=="transfer_failed",state
        assert not (b/"received"/p2["recovery_id"]/sources[1].name).exists()
        tx,rx=transfer(a,b,ba,bb,sources[1],p2,resume=True)
        assert CHUNK<=tx["data"]["resumed_bytes"]==rx["data"]["resumed_bytes"]<p2["size"]
        assert sha(b/"received"/p2["recovery_id"]/sources[1].name)==sha(sources[1])
        assert sha(first)==sha(sources[0]) and first.stat().st_mtime_ns==mtime and file_state(a,ba,plans[0])==before
        for root,batch in ((a,ba),(b,bb)):
            state=file_state(root,batch,p2)
            assert state["state"]=="completed" and state["attempts"]==2 and not state["retry_eligible"],state
        print(f"PASS failed file independently resumed {tx['data']['resumed_bytes']} bytes; completed first file unchanged; exact SHA-256",flush=True)
        # Reserve a local closed port to exercise per-file attempt exhaustion.
        with socket.socket() as closed:
            closed.bind(("127.0.0.1",0));addr=f"127.0.0.1:{closed.getsockname()[1]}"
            command=wrap(ba,dict(plans[2],op="checkpoint_send",address=addr,path=str(sources[2])))
            for _ in range(4):reject(a,command)
            reject(a,command,"not eligible")
        state=file_state(a,ba,plans[2])
        assert state["state"]=="failed" and state["attempts"]==4 and not state["retry_eligible"],state
        print("PASS durable independent retry budget; fifth attempt denied",flush=True)
        transfer(a,b,ba,bb,sources[3],plans[3],interrupt=True)
        state=file_state(b,bb,plans[3])
        assert state["state"]=="running",state
        assert request(b,{"op":"batch_recover","id":bb})=={"interrupted":1,"requires_manual_review":True}
        state=file_state(b,bb,plans[3])
        assert state["state"]=="interrupted" and not state["retry_eligible"] and state["reason"]=="publication_unknown",state
        reject(b,wrap(bb,dict(plans[3],op="checkpoint_resume_receive",address=endpoint())),"not eligible")
        assert not (b/"received"/plans[3]["recovery_id"]/sources[3].name).exists()
        print("PASS killed owner reconciled as publication unknown; blind replay denied",flush=True)

if __name__=="__main__":main()
