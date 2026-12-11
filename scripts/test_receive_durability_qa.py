"""Isolated same-PC authenticated receiver policy regression, no personal data."""
import os, tempfile, threading, time
from pathlib import Path
from test_beta_discovery import ROOT, request, sha
from test_parallel_transfer_qa import Receiver

def main():
    with tempfile.TemporaryDirectory(prefix="durability-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp)
        a,b=base/"sender",base/"receiver"
        a.mkdir(); b.mkdir()
        host=request(a,{"op":"local_addresses"})["addresses"][0]
        receiver=Receiver(b,host)
        try:
            for idx,(choice,expected,batch) in enumerate([
                ("fast_transfer","fast_transfer",False),
                ("secure_storage","secure_storage",False),
                ("invalid","secure_storage",False),
                (None,"secure_storage",False),
                ("fast_transfer","secure_storage",True)
            ]):
                files=[]
                for n in range(2 if batch else 1):
                    p=a/f"fixture-{idx}-{n}.bin"
                    p.write_bytes(os.urandom(4*1024*1024+17))
                    files.append({"path":str(p),"name":p.name})
                prep=request(a,{"op":"offer_prepare","card":receiver.card,"files":files})
                result={}
                def send():
                    try: result["sent"]=request(a,{"op":"offer_send","card":receiver.card,"address":receiver.address,"name":"Durability QA","session":prep["session"],"files":files,"direct":True})
                    except Exception as e:result["error"]=str(e)
                t=threading.Thread(target=send,daemon=True);t.start()
                deadline=time.monotonic()+15
                offer=None
                while time.monotonic()<deadline and t.is_alive():
                    offer=next((o for o in receiver.call({"op":"offer_inbox"})["offers"] if o["session"]==prep["session"]),None)
                    if offer:break
                    time.sleep(.03)
                assert offer, result
                q={"op":"offer_accept","offer":offer,"quick":False}
                if idx==0:
                    for invalid in [True, 1, [], {"mode":"fast_transfer"}]:
                        try: receiver.call(dict(q,receive_durability=invalid))
                        except RuntimeError as exc:
                            assert "schema" in str(exc).lower(),str(exc)
                        else:raise AssertionError("Malformed preference accepted")
                    assert any(o["session"]==prep["session"] for o in receiver.call({"op":"offer_inbox"})["offers"])
                    print("PASS four malformed preference types rejected; original offer remains pending",flush=True)
                if choice is not None:q["receive_durability"]=choice
                received=receiver.call(q);t.join(30)
                assert not t.is_alive() and "error" not in result,result
                assert received["storage_verification"]==expected,received
                assert received["count"]==result["sent"]["count"]==len(files)
                dest=Path(received["directory"])
                assert dest.resolve().is_relative_to(b.resolve())
                assert all(sha(dest/f["name"])==sha(Path(f["path"])) for f in files)
                print(f"PASS choice={choice!r} batch={batch} actual={expected} SHA-256={len(files)}/{len(files)}",flush=True)
            assert not list(b.rglob("*.partial"))
        finally:
            receiver.close()
if __name__=="__main__":main()
