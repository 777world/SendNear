"""Windows public destination acceptance, two isolated native processes.
No user data or production application profile. Synthetic files only.
"""
from __future__ import annotations
import os
from pathlib import Path
import socket
import tempfile
import time
from test_beta_discovery import ROOT, sha
from test_rc24_file_telemetry import Endpoint, reject

def wait(predicate, timeout: float=30):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        result=predicate()
        if result:return result
        time.sleep(.04)
    raise AssertionError("Timed out waiting for native granular state")

def row(endpoint:Endpoint,index:int):
    page=endpoint.call({"op":"granular_view","offset":index//16*16})
    assert page["total"]==18
    item=next(f for f in page["files"] if f["index"]==index)
    return page,item

def action(endpoint:Endpoint,page:dict,item:dict,op:str):
    req={"op":"granular_action","id":page["id"],"index":item["index"],"generation":item["generation"],"revision":item["revision"],"action":op}
    assert endpoint.call(req)["accepted"]
    return req

def main():
    with tempfile.TemporaryDirectory(prefix="release-windows-publication-",dir=ROOT/"verification") as tmp:
        root=Path(tmp)
        sendroot=root/"send";recvroot=root/"receive"
        sendroot.mkdir();recvroot.mkdir();public=root/"public";public.mkdir();(public/"fixture-00.bin").write_bytes(b"existing file")
        tx=Endpoint(sendroot);rx=Endpoint(recvroot)
        try:
            ip=rx.call({"op":"local_addresses"})["addresses"][0]
            with socket.socket() as sock:
                sock.bind((ip,0));port=sock.getsockname()[1]
            card=rx.call({"op":"identity"})["card"]
            rx.call({"op":"presence_start","name":"RC29 isolated receiver","port":port})
            files=[]
            for i in range(18):
                path=sendroot/f"fixture-{i:02}.bin"
                size=32*1024*1024 if i<4 else 0 if i==17 else 1024*1024+3
                with path.open("wb") as out:
                    for n in range(0,size,1024*1024):
                        out.write(os.urandom(min(1024*1024,size-n)))
                files.append({"name":path.name,"path":str(path)})
            req={"op":"granular_send","card":card,"address":f"{ip}:{port}","name":"RC29 synthetic sender","files":files}
            assert rx.call({"op":"granular_pending"})["enabled"] is False
            reject(tx,req)
            assert rx.call({"op":"granular_enable"})["enabled"]
            transfer=tx.submit(req)
            def review():
                offers=rx.call({"op":"granular_pending"})["offers"]
                if transfer.done():transfer.result()
                return offers[0] if offers else None
            offer=wait(review,20)
            assert len(offer["files"])==18
            assert rx.call({"op":"offer_inbox"})["offers"]==[]
            assert not (recvroot/"checkpoint-v2").exists()
            reject(rx,{"op":"granular_accept","session":offer["session"],"review":"0"*64})
            receive=rx.submit({"op":"granular_accept","session":offer["session"],"review":offer["review"],"destination":str(public)})
            # Local controls are available before the sender receives its first data grants.
            def find_queued():
                data=rx.call({"op":"granular_view","offset":0})
                if data.get("active") and data.get("total")==18:return row(rx,16)
                if receive.done():receive.result()
                return None
            p,f=wait(find_queued,10)
            assert f["state"]=="queued",f
            stale=action(rx,p,f,"pause")
            reject(rx,stale)
            p,f= row(rx,15);assert f["state"]=="queued",f
            action(rx,p,f,"cancel")
            # A separate sender-side page request goes across the authenticated control path.
            def remote_paused():
                p,f=row(tx,16)
                return (p,f) if f["state"]=="paused" else None
            p,f=wait(remote_paused,10)
            assert p["active"] and f["resume"]
            reject(tx,req) # exclusive admission
            reject(rx,{"op":"receive","address":f"{ip}:{port}","listen":False})
            def remaining_finished():
                p,f=row(rx,17)
                return f["state"]=="private_verified"
            wait(remaining_finished,40)
            p,f=row(tx,16);assert f["state"]=="paused"
            action(tx,p,f,"resume")
            sent=transfer.result(timeout=25);received=receive.result(timeout=25)
            assert sent["completed"]==received["completed"]==17,(sent,received)
            assert sent["failed_lanes"]==received["failed_lanes"]==0
            assert sent["verified_files"]==[]
            receipts=received["verified_files"]
            assert len(receipts)==17
            assert [r["index"] for r in receipts]==[i for i in range(18) if i!=15]
            saved=received["saved_files"]
            assert len(saved)==17 and not received["private_only"]
            assert [r["index"] for r in saved]==[i for i in range(18) if i!=15]
            for r,item in zip(receipts,saved):
                source=Path(files[r["index"]]["path"])
                private=recvroot/"received"/r["relative"]
                target=Path(item["path"])
                # Windows canonical paths may have an extended-length prefix. Compare
                # actual directory and file identities, not path spellings.
                expected=public/received["id"]/source.name
                assert target.parent.samefile(expected.parent), (str(target),str(expected))
                assert target.samefile(expected), (str(target),str(expected))
                assert r["name"]==source.name==target.name
                assert r["size"]==source.stat().st_size==target.stat().st_size
                assert not item["private_retained"] and not private.exists()
                assert sha(target)==sha(source)
            assert (public/"fixture-00.bin").read_bytes()==b"existing file"
            for endpoint in (tx,rx):
                first=endpoint.call({"op":"granular_view","offset":0})
                second=endpoint.call({"op":"granular_view","offset":16})
                assert not first["active"] and not second["active"]
                allrows=first["files"]+second["files"]
                assert len(allrows)==18
                assert sum(f["state"]=="private_verified" for f in allrows)==17
                assert allrows[15]["state"]=="cancelled"
                assert all(not(f["pause"] or f["resume"] or f["cancel"]) for f in allrows)
            assert not (public/received["id"]/files[15]["name"]).exists()
            assert len(list((public/received["id"]).iterdir()))==17
            assert rx.call({"op":"granular_disable"})["enabled"] is False
            print("PASS Windows public destination via actual FFI: 18-file two-page manifest; explicit review; local pause/cancel; remote resume; stale and legacy overlap rejected; 17/17 SHA256 matched",flush=True)
        finally:
            tx.close();rx.close()
if __name__=="__main__":main()
