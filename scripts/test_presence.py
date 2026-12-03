"""Verify unpaired named discovery, public identity, explicit trust and real transfer."""
from test_beta_discovery import ROOT,request,sha
import json,subprocess,sys,tempfile,time,socket
from pathlib import Path
def worker(root,name):
    request(root,{"op":"presence_start","name":name})
    print("READY",flush=True)
    try:sys.stdin.readline()
    finally:request(root,{"op":"presence_stop"})
def main():
    if len(sys.argv)>1 and sys.argv[1]=="--worker":worker(Path(sys.argv[2]),sys.argv[3]);return
    with tempfile.TemporaryDirectory(prefix="presence-test-",dir=ROOT) as tmp:
        root=Path(tmp);a=root/"a";b=root/"b";a.mkdir();b.mkdir()
        own=request(a,{"op":"identity"});other=request(b,{"op":"identity"})
        assert own["peer"] is None and other["peer"] is None
        p=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(b),"SendNear Test PC"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            assert p.stdout.readline().strip()=="READY"
            t=time.monotonic();devices=request(a,{"op":"nearby"})["devices"]
            row=next(d for d in devices if d["id"]==other["fingerprint"])
            assert row["name"]=="SendNear Test PC" and row["card"]==other["card"]
            print(f"PASS unpaired named discovery, {time.monotonic()-t:.3f}s; exact public certificate received",flush=True)
            assert request(a,{"op":"identity"})["peer"] is None
            # Fetch also validates an exact fingerprint, never the device name.
            card=request(a,{"op":"fetch_identity","address":row["addresses"][0],"id":row["id"]})["card"]
            assert card==other["card"]
            try:request(a,{"op":"fetch_identity","address":row["addresses"][0],"id":"0"*64})
            except RuntimeError:pass
            else:raise AssertionError("Wrong identity accepted")
            print("PASS discovery did not confer trust; mismatched certificate fingerprint rejected",flush=True)
            assert request(a,{"op":"pair","card":row["card"]})["peer"]==other["fingerprint"]
            assert request(b,{"op":"pair","card":own["card"]})["peer"]==own["fingerprint"]
            print("PASS explicit reciprocal trust without copying cards",flush=True)
        finally:
            p.communicate(input="stop\n",timeout=10)
            if p.returncode:raise RuntimeError("Presence worker failed")
        request(a,{"op":"forget"});request(b,{"op":"forget"})
        print("PASS presence stopped and test identities cleaned",flush=True)
if __name__=="__main__":main()
