"""Real TLS QR authorization, one batch only; isolated identities and fixture."""
import json,os,socket,subprocess,sys,tempfile,time
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_live_qr import fail
host=sys.argv[1]
with tempfile.TemporaryDirectory(prefix="qr-auto-qa-",dir=ROOT/"tooling") as tmp:
    a,b,c=(Path(tmp)/x for x in "abc")
    for p in (a,b,c):p.mkdir()
    ids=[request(p,{"op":"identity"}) for p in (a,b,c)]
    with socket.socket() as sock:sock.bind((host,0));port=sock.getsockname()[1]
    request(b,{"op":"presence_start","name":"QA receiver","port":port})
    try:
        qr=request(b,{"op":"qr_open","name":"QA receiver","receive_next":True})
        request(a,{"op":"qr_connect","name":"QA sender","port":45843,"code":qr["code"],"receive_next":True})
        assert request(b,{"op":"offer_inbox"})["qr_peer"]==ids[0]["fingerprint"]
        assert request(a,{"op":"offer_inbox"})["qr_peer"]==ids[1]["fingerprint"]
        request(b,{"op":"qr_close","token":qr["token"]})
        assert all(request(p,{"op":"identity"})["peer"] is None for p in (a,b,c))
        f=a/"qr-fixture.bin";f.write_bytes(os.urandom(8*1024*1024))
        for sender,allowed in ((c,False),(a,True),(a,False)):
            files=[{"path":str(f),"name":f.name}]
            prep=request(sender,{"op":"offer_prepare","card":ids[1]["card"],"files":files})
            q={"op":"offer_send","card":ids[1]["card"],"address":f"{host}:{port}","session":prep["session"],"name":"QA sender","files":files,"direct":True}
            proc=subprocess.Popen([sys.executable,str(ROOT/"scripts/test_offer_lifecycle.py"),"--worker",str(sender),json.dumps(q)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
            try:
                end=time.monotonic()+10;offer=None
                while time.monotonic()<end:
                    offer=next((v for v in request(b,{"op":"offer_inbox"})["offers"] if v["session"]==prep["session"]),None)
                    if offer:break
                    time.sleep(.025)
                assert offer
                accept={"op":"offer_accept","offer":offer,"qr_auto":True}
                if allowed:
                    result=request(b,accept)
                    assert result["count"]==1 and sha(Path(result["directory"])/f.name)==sha(f)
                    assert request(b,{"op":"offer_inbox"})["qr_peer"] is None
                    print("PASS one QR-authorized real transfer SHA-256 verified",flush=True)
                else:
                    fail(lambda:request(b,accept))
                    request(b,{"op":"offer_decline","offer":offer})
                    print("PASS unauthorized peer or second batch rejected",flush=True)
                out,err=proc.communicate("result\n",timeout=30)
                res=json.loads(out.strip());assert ("data" in res)==allowed,res
            finally:
                if proc.poll() is None:proc.kill();proc.wait()
        print("PASS no persistent trust created",flush=True)
    finally:request(b,{"op":"presence_stop"})
