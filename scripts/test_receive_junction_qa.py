"""Check real release engine refuses an existing junction before accepting payload.
All directories and identities are isolated synthetic fixtures on the same PC."""
import _winapi,json,os,socket,subprocess,sys,tempfile,time
from pathlib import Path
from test_beta_discovery import ROOT,request
with tempfile.TemporaryDirectory(prefix="sendnear-junction-qa-",dir=ROOT/"tooling") as tmp:
    base=Path(tmp);a=base/"sender";b=base/"receiver";target=base/"target";link=base/"junction"
    for p in (a,b,target):p.mkdir()
    sentinel=target/"untouched.txt";sentinel.write_bytes(b"preserve")
    _winapi.CreateJunction(str(target),str(link))
    try:
        assert os.path.isjunction(link)
        ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        f=a/"fixture.bin";f.write_bytes(b"synthetic test only")
        with socket.socket() as sock:sock.bind(("127.0.0.1",0));addr="127.0.0.1:"+str(sock.getsockname()[1])
        rx={"op":"receive","listen":True,"address":addr,"receive_dir":str(link/"child")}
        proc=subprocess.Popen([sys.executable,str(ROOT/"scripts/test_beta_discovery.py"),"--worker",str(b),json.dumps(rx)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            time.sleep(.7)
            try:request(a,{"op":"send","listen":False,"address":addr,"files":[{"path":str(f),"name":"fixture.bin"}]})
            except RuntimeError:pass
            else:raise AssertionError("Sender unexpectedly succeeded")
            out,err=proc.communicate(timeout=15)
            assert proc.returncode!=0 and "Unsafe receive directory" in out+err,(out,err)
            assert list(target.iterdir())==[sentinel] and sentinel.read_bytes()==b"preserve"
            print("PASS real TLS receive refused existing junction, no target changes")
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    finally:
        os.rmdir(link)
