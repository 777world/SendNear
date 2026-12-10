"""Mixed-direction native integration; isolated Windows roots and synthetic peers."""
from __future__ import annotations
import argparse
import json
import socket
import tempfile
import threading
import time
from pathlib import Path
from types import SimpleNamespace
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver,make_offer,reject

def mixed(outgoing,incoming):
    return {"op":"parallel_exchange","requests":[json.dumps(outgoing),json.dumps(incoming)]}

def launch(fn):
    result=[]; errors=[]
    def run():
        try: result.append(fn())
        except Exception as e: errors.append(str(e))
    t=threading.Thread(target=run,daemon=True); t.start()
    return t,result,errors

def wait_for(fn,seconds=12):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        result=fn()
        if result:return result
        time.sleep(.02)
    raise AssertionError("Timed out waiting for synthetic transfer")

def trial(root,host,receiver,sender,central,kill_sender=False):
    tag="cancel-rx" if kill_sender else "exchange"
    outgoing=make_offer(root,receiver,tag+"-out",256*1024)
    # Prepare sender on its own native process; keep its file outside the central inbox.
    source=sender.root/(tag+"-in.bin")
    source.write_bytes(b"isolated incoming data"* (1024 if kill_sender else 1024*1024))
    files=[{"name":source.name,"path":str(source)}]
    prep=sender.call({"op":"offer_prepare","card":central.card,"files":files})
    incoming={"op":"offer_send","card":central.card,"address":central.address,"name":"Mixed QA source",
              "session":prep["session"],"files":files,"direct":True}
    tx,tdata,terr=launch(lambda:sender.call(incoming))
    pending=wait_for(lambda:next((o for o in request(root,{"op":"offer_inbox"})["offers"]
                          if o["session"]==incoming["session"]),None))
    approve={"op":"offer_accept","offer":pending}
    # Exact consent, default inbox only, manual approval.
    for bad in [dict(approve,quick=True),dict(approve,qr_auto=True),
                dict(approve,receive_dir=str(root/"other-inbox")),
                dict(approve,offer=dict(pending,bytes=pending["bytes"]+1))]:
        reject(root,mixed(outgoing,bad))
    assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
    if kill_sender:
        sender.close();tx.join(5)
    run,result,errors=launch(lambda:request(root,mixed(outgoing,approve)))
    try:
        rows=wait_for(lambda:(lambda a:a if len(a)==2 else None)(request(root,{"op":"transfer_active_list"})["transfers"]))
        ids={x["direction"]:x["id"] for x in rows}
        assert set(ids)=={"send","receive"} and len(set(ids.values()))==2
        assert request(root,{"op":"transfer_active"})["transfer"] is None
        if kill_sender:
            assert request(root,{"op":"transfer_cancel","id":ids["receive"]})["cancel_requested"]
        out_offer=wait_for(lambda:next((o for o in receiver.call({"op":"offer_inbox"})["offers"]
                               if o["session"]==outgoing["session"]),None))
        dest=receiver.call({"op":"offer_accept","offer":out_offer})
        run.join(25)
        assert not run.is_alive() and not errors,errors
        by_dir={x["direction"]:x for x in result[0]["transfers"]}
        assert by_dir["send"]["state"]=="completed",by_dir
        assert by_dir["receive"]["state"]==("cancelled" if kill_sender else "completed"),by_dir
        assert sha(Path(dest["directory"])/outgoing["files"][0]["name"])==sha(Path(outgoing["files"][0]["path"]))
        if kill_sender:
            assert not any((root/"received").rglob(source.name))
        else:
            tx.join(25)
            assert not tx.is_alive() and not terr,terr
            inbound=by_dir["receive"]["data"]
            directory=Path(inbound["directory"]).resolve()
            assert directory.is_relative_to((root/"received").resolve())
            assert sha(directory/source.name)==sha(source)
        history={x["id"]:(x["direction"],x["state"]) for x in request(root,{"op":"transfer_history","limit":10})["attempts"]}
        for direction,id in ids.items():assert history[id]==(direction,by_dir[direction]["state"])
        assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
        print("PASS "+("incoming cancellation preserves outgoing send; no incoming publication" if kill_sender else
                       "overlapping send and receive, exact consent, isolated inbox, independent SHA-256 and lifecycle"),flush=True)
    finally:
        if run.is_alive():
            for row in request(root,{"op":"transfer_active_list"})["transfers"]:
                request(root,{"op":"transfer_cancel","id":row["id"]})
            run.join(10)

def main():
    parser=argparse.ArgumentParser();parser.add_argument("--portable",action="store_true");args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="mixed-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);root=base/"central";root.mkdir()
        identity=request(root,{"op":"identity"})
        peers=[]
        if args.portable:
            p=base/"peer";p.mkdir()
            peer=SimpleNamespace(card=request(p,{"op":"identity"})["card"],address="127.0.0.1:45843")
            out=make_offer(root,peer,"portable",17)
            reject(root,mixed(out,{"op":"receive","address":peer.address}))
            reject(root,mixed(out,out))
            assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
            print("PASS portable mixed command rejects unapproved receive and send/send substitution",flush=True)
            return
        host=request(root,{"op":"local_addresses"})["addresses"][0]
        with socket.socket() as sock:
            sock.bind((host,0));port=sock.getsockname()[1]
        central=SimpleNamespace(card=identity["card"],address=f"{host}:{port}")
        request(root,{"op":"presence_start","name":"Mixed isolated QA","port":port})
        try:
            for name in ("recipient","sender","crash-sender"):
                p=base/name;p.mkdir();peers.append(Receiver(p,host))
            trial(root,host,peers[0],peers[1],central)
            trial(root,host,peers[0],peers[2],central,True)
        finally:
            for p in peers:p.close()
            request(root,{"op":"presence_stop"})

if __name__=="__main__":main()
