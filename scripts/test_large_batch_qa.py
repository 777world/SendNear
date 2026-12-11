"""Isolated actual authenticated batch transfer with 100 files and independent SHA-256."""
import os,tempfile,time,threading
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver

def main():
    with tempfile.TemporaryDirectory(prefix="large-batch-",dir=ROOT/"verification") as tmp:
        base=Path(tmp); sender=base/"sender"; receiver=base/"receiver"; sender.mkdir(); receiver.mkdir()
        host=request(sender,{"op":"local_addresses"})["addresses"][0]
        peer=Receiver(receiver,host)
        result={}; thread=None
        try:
            files=[]
            for i in range(100):
                p=sender/f"fixture-{i:03}.bin"
                p.write_bytes(os.urandom(1048576))
                files.append({"name":p.name,"path":str(p)})
            expected={f["name"]:sha(Path(f["path"])) for f in files}
            prep=request(sender,{"op":"offer_prepare","card":peer.card,"files":files})
            def send():
                try:
                    result["sent"]=request(sender,{"op":"offer_send","card":peer.card,"address":peer.address,"name":"Large batch QA","session":prep["session"],"files":files,"direct":True})
                except Exception as exc:result["error"]=str(exc)
            thread=threading.Thread(target=send,daemon=True);thread.start()
            deadline=time.monotonic()+15; offer=None
            while time.monotonic()<deadline and thread.is_alive():
                offer=next((o for o in peer.call({"op":"offer_inbox"})["offers"] if o["session"]==prep["session"]),None)
                if offer:break
                time.sleep(.025)
            assert offer and offer["count"]==100 and offer["bytes"]==104857600,(offer,result)
            started=time.monotonic()
            received=peer.call({"op":"offer_accept","offer":offer,"quick":False})
            thread.join(30)
            elapsed=time.monotonic()-started
            assert not thread.is_alive() and "error" not in result,result
            assert result["sent"]["count"]==received["count"]==100
            dest=Path(received["directory"])
            assert dest.resolve().is_relative_to(receiver.resolve())
            assert all(sha(dest/name)==digest for name,digest in expected.items())
            assert not list(receiver.rglob("*.partial"))
            print(f"PASS 100/100 files; 100 MiB; independent SHA-256; accept-to-verified {elapsed:.3f}s; isolated same-PC TLS only",flush=True)
        finally:
            peer.close()
            if thread and thread.is_alive():thread.join(5)

if __name__=="__main__":main()
