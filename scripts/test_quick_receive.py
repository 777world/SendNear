"""Real offer/approval tests for explicit and certificate-pinned quick receive.
Two temporary Windows identities and directories; never alters the live app.
"""
from test_beta_discovery import ROOT,request,sha
import argparse,json,os,subprocess,sys,tempfile,time
from pathlib import Path

def attempt(root,offer,quick):
    try:request(root,{"op":"offer_accept","offer":offer,"quick":quick})
    except RuntimeError:return
    raise AssertionError("Unauthorized offer accepted")

def trial(a,b,host,quick):
    ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
    source=a/"payload.bin";source.write_bytes(os.urandom(262144))
    files=[{"path":str(source),"name":"payload.bin"}]
    prep=request(a,{"op":"offer_prepare","card":bi["card"],"files":files})
    req={"op":"offer_send","card":bi["card"],"address":host+":45843","name":"SendNear QA","session":prep["session"],"files":files}
    proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(a),json.dumps(req)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    try:
        deadline=time.monotonic()+16;offer=None
        while time.monotonic()<deadline:
            offer=next((o for o in request(b,{"op":"offer_list"})["offers"] if o["session"]==prep["session"]),None)
            if offer:break
        if not offer:raise AssertionError("Offer not found")
        assert offer["code"]==prep["code"]
        attempt(b,dict(offer,code="wrong"),quick)
        if not quick:attempt(b,offer,True)
        else:attempt(b,dict(offer,bytes=1073741825),True)
        result=request(b,{"op":"offer_accept","offer":offer,"quick":quick})
        out,err=proc.communicate(timeout=25)
        if proc.returncode:raise RuntimeError(err or out)
        assert json.loads(out)["count"]==result["count"]==1
        assert sha(Path(result["directory"])/"payload.bin")==sha(source)
        print("PASS", "pinned quick receive" if quick else "explicit consent; unpaired quick receive rejected","SHA-256 verified",flush=True)
    finally:
        if proc.poll() is None:proc.kill();proc.wait(timeout=5)

def main():
    if len(sys.argv)>1 and sys.argv[1]=="--worker":
        print(json.dumps(request(Path(sys.argv[2]),json.loads(sys.argv[3]))),flush=True);return
    p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="quick-qa-",dir=ROOT) as tmp:
        a=Path(tmp)/"a";b=Path(tmp)/"b";a.mkdir();b.mkdir()
        trial(a,b,args.host,False)
        ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        trial(a,b,args.host,True);trial(b,a,args.host,True)
        request(a,{"op":"forget"});request(b,{"op":"forget"})
        trial(b,a,args.host,False)
        print("PASS explicit/quick receive both ways; bad code, unpaired quick and oversized quick rejected",flush=True)

if __name__=="__main__":main()
