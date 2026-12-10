"""Actual TCP fault injection for the native checkpoint reconnection protocol."""
from __future__ import annotations
import json
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import threading
import time
from test_beta_discovery import ROOT,request,sha
from test_checkpoint_qa import CHUNK,endpoint,spawn

class DropProxy:
    """One transparent TCP relay; reset both sockets after enough encrypted data."""
    def __init__(self,target):
        self.listener=socket.socket()
        self.listener.bind(("127.0.0.1",0));self.listener.listen(1);self.listener.settimeout(15)
        self.address=f"127.0.0.1:{self.listener.getsockname()[1]}"
        self.target=target;self.dropped=False;self.error=None;self.bytes=0
        self.thread=threading.Thread(target=self.run,daemon=True);self.thread.start()
    def run(self):
        client=upstream=None
        try:
            client,_=self.listener.accept()
            upstream=socket.create_connection(self.target,timeout=10)
            client.settimeout(10);upstream.settimeout(10)
            def reverse():
                try:
                    while data:=upstream.recv(65536):client.sendall(data)
                except OSError:pass
            reader=threading.Thread(target=reverse,daemon=True);reader.start()
            # Limit network bytes to avoid completing the file; give receiver
            # time to sync a verified 4 MiB checkpoint.
            while self.bytes<3*CHUNK:
                data=client.recv(65536)
                if not data:raise RuntimeError("Sender closed before injected fault")
                upstream.sendall(data);self.bytes+=len(data)
            time.sleep(.15)
            self.dropped=True
        except Exception as e:self.error=str(e)
        finally:
            for s in (client,upstream):
                if s:
                    try:s.setsockopt(socket.SOL_SOCKET,socket.SO_LINGER,struct.pack("HH",1,0))
                    except OSError:pass
                    s.close()
            self.listener.close()
    def close(self):
        self.listener.close();self.thread.join(15)
        assert not self.thread.is_alive(),"Relay did not terminate"

def response(proc,timeout=45):
    out,err=proc.communicate(timeout=timeout)
    assert proc.returncode==0,(out,err)
    return json.loads(out)

def main():
    with tempfile.TemporaryDirectory(prefix="reconnect-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);a,b,other=(base/n for n in ("sender","receiver","other"))
        for root in (a,b,other):root.mkdir()
        ai,bi=request(a,{"op":"identity"}),request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        request(other,{"op":"identity"});request(other,{"op":"pair","card":bi["card"]})
        source=a/"network.bin"
        with source.open("wb") as f:
            for i in range(20):f.write(bytes([i])*CHUNK)
            f.write(b"tail")
        plan=request(a,{"op":"checkpoint_plan","path":str(source),"name":source.name})
        addr=endpoint()
        send=dict(plan,op="checkpoint_send",path=str(source),reconnect_attempts=2)
        recv=dict(plan,op="checkpoint_receive",address=addr,reconnect_attempts=2)
        # Validate retry policy and candidate lists before doing any transfer.
        for bad in [dict(send,address=addr,reconnect_attempts=4),dict(send,address=addr,fallback_addresses=[addr]),
                    dict(send,address=addr,reconnect_attempts=0,fallback_addresses=[endpoint()])]:
            try:request(a,bad)
            except RuntimeError:pass
            else:raise AssertionError("Invalid retry policy accepted")
        # A closed endpoint forces initial route failure and bounded retry.
        closed=endpoint()
        with socket.socket() as blocked:
            # Keep the port reserved but not listening; no real service involved.
            blocked.bind(("127.0.0.1",int(closed.rsplit(":",1)[1])))
            t=time.monotonic()
            try:request(a,dict(send,address=closed))
            except RuntimeError as e:assert "Reconnect budget exhausted after 2 retries" in str(e),str(e)
            else:raise AssertionError("Closed endpoint succeeded")
            assert time.monotonic()-t>=.65
        print("PASS retry budget and candidate validation; unreachable endpoint stops after two retries",flush=True)
        # The local owner can stop reconnection during its retry backoff.
        with socket.socket() as blocked:
            blocked.bind(("127.0.0.1",0))
            closed=f"127.0.0.1:{blocked.getsockname()[1]}"
            errors=[]
            def retrying():
                try:request(a,dict(send,address=closed,reconnect_attempts=3))
                except RuntimeError as e:errors.append(str(e))
            thread=threading.Thread(target=retrying,daemon=True);thread.start()
            deadline=time.monotonic()+20
            accepted=False
            while thread.is_alive() and time.monotonic()<deadline:
                row=request(a,{"op":"transfer_active"})["transfer"]
                if row and row["reconnecting"]:
                    assert not request(other,{"op":"transfer_pause","id":row["id"]})["pause_requested"]
                    accepted=request(a,{"op":"transfer_pause","id":row["id"]})["pause_requested"]
                    if accepted:break
                time.sleep(.005)
            thread.join(25)
            assert accepted and not thread.is_alive() and errors==["Transfer paused"],errors
            assert request(a,{"op":"transfer_history","limit":1})["attempts"][0]["state"]=="paused"
        print("PASS local pause during retry backoff prevents further reconnects",flush=True)
        # Run one transfer across a real injected reset, then the approved
        # fallback endpoint, without restarting either native process.
        proxy=DropProxy(("127.0.0.1",int(addr.rsplit(":",1)[1])))
        rx=spawn(b,recv);tx=None
        try:
            time.sleep(.5)
            tx=spawn(a,dict(send,address=proxy.address,fallback_addresses=[addr]))
            sender=response(tx);receiver=response(rx)
            assert proxy.dropped and not proxy.error,proxy.error
            assert sender["ok"] and receiver["ok"],(sender,receiver)
            sd,rd=sender["data"],receiver["data"]
            assert sd["reconnects"]==rd["reconnects"]==1,(sd,rd)
            assert CHUNK<=sd["resumed_bytes"]==rd["resumed_bytes"]<plan["size"]
            assert sd["transmitted_bytes"]==rd["transmitted_bytes"]==plan["size"]-sd["resumed_bytes"]
            assert sha(source)==sha(b/"received"/plan["recovery_id"]/source.name)
            assert request(a,{"op":"transfer_history","limit":1})["attempts"][0]["id"]==sd["transfer_id"]
            assert request(b,{"op":"transfer_history","limit":1})["attempts"][0]["id"]==rd["transfer_id"]
            print(f"PASS actual TCP reset; same invocation resumed {sd['resumed_bytes']} bytes via approved fallback; SHA-256 identical",flush=True)
        finally:
            for p in (tx,rx):
                if p and p.poll() is None:p.kill();p.wait(timeout=5)
            proxy.close()
        # A failed peer authentication must not be converted to a retry.
        plan2=request(a,{"op":"checkpoint_plan","path":str(source),"name":"mismatch.bin"})
        addr2=endpoint()
        rx=spawn(b,dict(plan2,op="checkpoint_receive",address=addr2,reconnect_attempts=2))
        tx=None
        try:
            time.sleep(.5)
            tx=spawn(other,dict(plan2,op="checkpoint_send",address=addr2,path=str(source),reconnect_attempts=0))
            receiver=response(rx,10);sender=response(tx,10)
            assert not receiver["ok"] and not sender["ok"],(receiver,sender)
            assert "budget exhausted" not in receiver["error"].lower()
            assert not (b/"checkpoint-v1"/plan2["recovery_id"]).exists()
            print("PASS wrong peer certificate fails immediately without retained storage",flush=True)
        finally:
            for p in (tx,rx):
                if p and p.poll() is None:p.kill();p.wait(timeout=5)

if __name__=="__main__":main()
