"""RC24 read-only per-file telemetry on both ends of a real encrypted local batch.
No physical device, production profile or network outside the local interface is used.
"""
from __future__ import annotations
import concurrent.futures as futures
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

def worker(root: Path) -> None:
    lock=threading.Lock()
    def run(line: str) -> None:
        msg=json.loads(line)
        try:
            response={"id":msg["id"],"ok":True,"data":request(root,msg["request"])}
        except Exception as exc:
            response={"id":msg["id"],"ok":False,"error":str(exc)}
        with lock:
            print(json.dumps(response),flush=True)
    with futures.ThreadPoolExecutor(max_workers=4) as pool:
        for line in sys.stdin:
            pool.submit(run,line)

class Endpoint:
    def __init__(self, root: Path, rate: int=0):
        self.root=root
        env=dict(os.environ,SENDNEAR_STREAM_KIB_PER_SECOND=str(rate))
        self.proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(root)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf-8",env=env)
        self.lock=threading.Lock()
        self.pending: dict[int,futures.Future] = {}
        self.serial=0
        self.reader=threading.Thread(target=self.read,daemon=True)
        self.reader.start()
    def read(self) -> None:
        assert self.proc.stdout is not None
        try:
            for line in self.proc.stdout:
                result=json.loads(line)
                with self.lock:
                    future=self.pending.pop(result["id"],None)
                if future is not None:
                    if result["ok"]:future.set_result(result["data"])
                    else:future.set_exception(RuntimeError(result["error"]))
        finally:
            with self.lock:
                pending=list(self.pending.values());self.pending.clear()
            for future in pending:
                if not future.done():future.set_exception(RuntimeError("Endpoint exited"))
    def submit(self, req: dict) -> futures.Future:
        future=futures.Future()
        assert self.proc.stdin is not None
        with self.lock:
            self.serial+=1
            ident=self.serial
            self.pending[ident]=future
            self.proc.stdin.write(json.dumps({"id":ident,"request":req})+"\n")
            self.proc.stdin.flush()
        return future
    def call(self, req: dict, timeout: float=12) -> dict:
        return self.submit(req).result(timeout=timeout)
    def close(self) -> None:
        if self.proc.poll() is None:self.proc.kill()
        self.proc.wait(timeout=5)
        self.reader.join(timeout=5)
        for stream in (self.proc.stdin,self.proc.stdout):
            if stream is not None:stream.close()

def reject(endpoint: Endpoint, req: dict) -> None:
    try:endpoint.call(req)
    except RuntimeError:return
    raise AssertionError("Invalid command accepted")

def snapshot(endpoint: Endpoint, previous: dict, expected: list[dict]) -> tuple[bool,bool]:
    active=endpoint.call({"op":"transfer_active_list"})["transfers"]
    if not active:return False,False
    assert len(active)==1,active
    row=active[0]
    if not row["file_tracking_available"]:return False,False
    ident=row["id"]
    rows=[]
    try:
        for offset in range(0,len(expected),32):
            data=endpoint.call({"op":"transfer_file_list","id":ident,"offset":offset,"limit":32})
            assert data["id"]==ident and data["offset"]==offset and data["total"]==len(expected)
            assert data["individual_controls"] is False
            rows.extend(data["files"])
    except RuntimeError as exc:
        if str(exc)=="Transfer is no longer active":return False,False
        raise
    assert len(rows)==len(expected)
    partial=False
    for i,(file,want) in enumerate(zip(rows,expected)):
        assert file["index"]==i and file["name"]==want["name"] and file["size"]==want["size"]
        assert 0<=file["payload_bytes"]<=file["size"] and 0<=file["verification_bytes"]<=file["size"]
        if file["state"] in ("verified","published"):assert file["payload_bytes"]==file["size"]
        if file["state"]=="queued":assert file["payload_bytes"]==0
        old=previous.get(i)
        if old is not None:
            assert file["payload_bytes"]>=old["payload_bytes"],(old,file)
            assert file["verification_bytes"]>=old["verification_bytes"],(old,file)
            if old["state"] in ("verified","published"):assert file["state"] in ("verified","published")
        previous[i]=file
        partial|=0<file["payload_bytes"]<file["size"]
    return True,partial

def main() -> None:
    with tempfile.TemporaryDirectory(prefix="rc24-file-telemetry-",dir=ROOT/"verification") as tmp:
        base=Path(tmp); txroot=base/"send";rxroot=base/"receive";other=base/"other"
        for folder in (txroot,rxroot,other):folder.mkdir()
        tx=Endpoint(txroot,2048);rx=Endpoint(rxroot)
        try:
            host=rx.call({"op":"local_addresses"})["addresses"][0]
            card=rx.call({"op":"identity"})["card"]
            with socket.socket() as sock:
                sock.bind((host,0));port=sock.getsockname()[1]
            rx.call({"op":"presence_start","name":"RC24 telemetry QA","port":port})
            files=[];expected=[]
            for i,size in enumerate([0,4*1024*1024]+[1024]*32+[8*1024*1024]):
                source=txroot/f"fixture-{i:03}.bin"
                source.write_bytes(os.urandom(size))
                files.append({"path":str(source),"name":source.name})
                expected.append({"name":source.name,"size":size,"sha256":sha(source)})
            prep=tx.call({"op":"offer_prepare","card":card,"files":files})
            sent=tx.submit({"op":"offer_send","card":card,"address":f"{host}:{port}","name":"RC24 telemetry QA","session":prep["session"],"files":files,"direct":True})
            deadline=time.monotonic()+15;offer=None
            while time.monotonic()<deadline:
                offer=next((item for item in rx.call({"op":"offer_inbox"})["offers"] if item["session"]==prep["session"]),None)
                if offer:break
                if sent.done():sent.result()
                time.sleep(.05)
            assert offer is not None
            received=rx.submit({"op":"offer_accept","offer":offer,"quick":False})
            prev=[{},{}];seen=[False,False];partial=[False,False];invalid_checked=False
            deadline=time.monotonic()+45
            while time.monotonic()<deadline and not (sent.done() and received.done()):
                for i,endpoint in enumerate((tx,rx)):
                    available,moving=snapshot(endpoint,prev[i],expected)
                    seen[i]|=available;partial[i]|=moving
                if all(seen) and not invalid_checked:
                    row=tx.call({"op":"transfer_active_list"})["transfers"][0]
                    ident=row["id"]
                    reject(tx,{"op":"transfer_file_list","id":ident,"offset":0,"limit":33})
                    reject(tx,{"op":"transfer_file_list","id":ident,"offset":128,"limit":32})
                    reject(tx,{"op":"transfer_file_list","id":"0"*32,"offset":0,"limit":32})
                    try:request(other,{"op":"transfer_file_list","id":ident,"offset":0,"limit":32})
                    except RuntimeError:pass
                    else:raise AssertionError("Other root accessed file telemetry")
                    invalid_checked=True
                time.sleep(.1)
            result=sent.result(timeout=5);received_result=received.result(timeout=5)
            assert result["count"]==received_result["count"]==len(expected)
            assert all(seen) and all(partial) and invalid_checked,(seen,partial,invalid_checked)
            dest=Path(received_result["directory"])
            assert dest.resolve().is_relative_to(rxroot.resolve())
            assert all(sha(dest/f["name"])==f["sha256"] for f in expected)
            assert not list(rxroot.rglob("*.partial"))
            print("PASS 35/35 files, sender and receiver live byte progress, two pages, zero-byte file, invalid requests rejected, SHA-256 all matched",flush=True)
        finally:
            tx.close();rx.close()

if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--worker":worker(Path(sys.argv[2]))
    else:main()
