"""Test custom LAN ports and authenticated direct transfers on the Windows engine.
Isolated fixture identities; never modifies the live application.
"""
import argparse,json,os,socket,subprocess,sys,tempfile,time
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_quick_receive import attempt

def trial(a,b,host):
    ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
    with socket.socket() as sock:sock.bind((host,0));port=sock.getsockname()[1]
    request(b,{"op":"presence_start","name":"SendNear port QA","port":port})
    try:
        endpoint=host+":"+str(port)
        assert request(a,{"op":"fetch_identity","address":endpoint,"id":bi["fingerprint"]})["card"]==bi["card"]
        source=a/"port-test.bin";source.write_bytes(os.urandom(65536))
        files=[{"name":source.name,"path":str(source)}]
        prep=request(a,{"op":"offer_prepare","card":bi["card"],"files":files})
        q={"op":"offer_send","card":bi["card"],"address":endpoint,"name":"SendNear QA","session":prep["session"],"files":files,"direct":True}
        proc=subprocess.Popen([sys.executable,str(ROOT/"scripts/test_quick_receive.py"),"--worker",str(a),json.dumps(q)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            deadline=time.monotonic()+15;offer=None
            while time.monotonic()<deadline:
                offer=next((x for x in request(b,{"op":"offer_list","peers":[]})["offers"] if x["session"]==prep["session"]),None)
                if offer:break
            if not offer:raise AssertionError("Custom-port direct offer not found")
            attempt(b,dict(offer,code="wrong"),False)
            result=request(b,{"op":"offer_accept","offer":offer,"quick":False})
            out,err=proc.communicate(timeout=25)
            if proc.returncode:raise RuntimeError(err or out)
            assert sha(Path(result["directory"])/source.name)==sha(source)
            print("PASS custom port",port,"direct mutual TLS, consent, SHA-256",flush=True)
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    finally:request(b,{"op":"presence_stop"})

def main():
    parser=argparse.ArgumentParser();parser.add_argument("--host",required=True);args=parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="port-qa-",dir=ROOT) as temp:
        a=Path(temp)/"a";b=Path(temp)/"b";a.mkdir();b.mkdir()
        for port in [0,443,65536]:
            try:request(a,{"op":"presence_start","name":"SendNear port QA","port":port})
            except RuntimeError:continue
            raise AssertionError("Invalid port accepted")
        trial(a,b,args.host);trial(b,a,args.host)
        print("PASS custom-port transfers in both directions; invalid ports rejected",flush=True)
if __name__=="__main__":main()
