"""Exercise actual offer, approval, mutual TLS and file verification on Windows."""
from test_beta_discovery import ROOT,request,sha
import argparse,json,os,subprocess,sys,tempfile,time
from pathlib import Path
def main():
    if len(sys.argv)>1 and sys.argv[1]=="--worker":
        print(json.dumps(request(Path(sys.argv[2]),json.loads(sys.argv[3]))),flush=True);return
    p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="offer-test-",dir=ROOT) as tmp:
        a=Path(tmp)/"a";b=Path(tmp)/"b";a.mkdir();b.mkdir()
        ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
        assert ai["peer"] is None and bi["peer"] is None
        files=[]
        for name,size in [("empty.txt",0),("small.bin",1024),("large.bin",16*1024*1024)]:
            path=a/name
            with path.open("wb") as f:
                left=size
                while left:
                    n=min(left,1048576);f.write(os.urandom(n));left-=n
            files.append({"name":name,"path":str(path)})
        prepared=request(a,{"op":"offer_prepare","card":bi["card"],"files":files})
        req={"op":"offer_send","card":bi["card"],"address":args.host+":45843","name":"Test sender","session":prepared["session"],"files":files}
        proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(a),json.dumps(req)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            deadline=time.monotonic()+12;offer=None
            while time.monotonic()<deadline:
                offers=request(b,{"op":"offer_list"})["offers"]
                offer=next((x for x in offers if x["session"]==prepared["session"]),None)
                if offer:break
            if not offer:raise RuntimeError("Offer not found")
            assert offer["code"]==prepared["code"] and offer["count"]==3
            assert not (b/"received").exists()
            bad=dict(offer,code="wrong")
            try:request(b,{"op":"offer_accept","offer":bad})
            except RuntimeError:pass
            else:raise RuntimeError("Invalid code accepted")
            assert not (b/"received").exists()
            print("PASS targeted offer found; no file before consent; invalid code rejected",flush=True)
            result=request(b,{"op":"offer_accept","offer":offer})
            out,err=proc.communicate(timeout=20)
            if proc.returncode:raise RuntimeError(err or out)
            sent=json.loads(out);assert sent["count"]==result["count"]==3
            for f in files:assert sha(Path(result["directory"])/f["name"])==sha(Path(f["path"]))
            assert request(a,{"op":"identity"})["peer"] is None and request(b,{"op":"identity"})["peer"] is None
            print("PASS explicit acceptance; 3 real files including 16 MiB and empty file; SHA-256 matched; no persistent trust",flush=True)
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
if __name__=="__main__":main()
