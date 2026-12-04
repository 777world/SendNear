"""Isolated actual SendNear direct-offer large-file regression, PC only.
No live app identity, user files, trust settings, or destination used.
"""
import argparse, ctypes, hashlib, json, os, shutil, socket, subprocess, sys, tempfile, threading, time
from pathlib import Path
from test_beta_discovery import ROOT, DLL, request, sha

def fixture(path, size):
    digest=hashlib.sha256()
    with path.open("xb") as f:
        remaining=size
        while remaining:
            data=os.urandom(min(4*1048576,remaining))
            f.write(data);digest.update(data);remaining-=len(data)
        f.flush();os.fsync(f.fileno())
    return digest.hexdigest()

def worker(root,req):
    try:
        print(json.dumps({"data":request(root,req)}),flush=True)
    except Exception as e:
        print(json.dumps({"error":str(e)}),flush=True)
        sys.exit(1)

def trial(root,sender,receiver,source,size,expected,host,label):
    ai=request(sender,{"op":"identity"});bi=request(receiver,{"op":"identity"})
    assert ai["card"]!=bi["card"]
    with socket.socket() as sock:
        sock.bind((host,0));port=sock.getsockname()[1]
    request(receiver,{"op":"presence_start","name":"SendNear isolated large QA","port":port})
    proc=None;thread=None
    dll=ctypes.CDLL(str(DLL))
    progress=dll.sendnear_progress;progress.argtypes=[ctypes.POINTER(ctypes.c_uint64)];progress.restype=ctypes.c_int
    cancel=dll.sendnear_cancel;cancel.restype=ctypes.c_int
    try:
        name=f"QA-{label}-{size}.bin"
        files=[{"path":str(source),"name":name}]
        t0=time.monotonic()
        prep=request(sender,{"op":"offer_prepare","card":bi["card"],"files":files})
        prepared=time.monotonic()
        q={"op":"offer_send","card":bi["card"],"address":f"{host}:{port}","session":prep["session"],"name":"SendNear large QA sender","files":files,"direct":True}
        proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(sender),json.dumps(q)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        deadline=time.monotonic()+15;offer=None
        while time.monotonic()<deadline:
            if proc.poll() is not None:raise RuntimeError(proc.communicate())
            offer=next((v for v in request(receiver,{"op":"offer_inbox"})["offers"] if v["session"]==prep["session"]),None)
            if offer:break
            time.sleep(.025)
        assert offer and offer["session"]==prep["session"],"No matching test offer"
        assert offer["bytes"]==size and offer["count"]==1,offer
        accepted=time.monotonic();result={}
        def receive():
            try:result["data"]=request(receiver,{"op":"offer_accept","offer":offer,"quick":False})
            except Exception as e:result["error"]=str(e)
        thread=threading.Thread(target=receive);thread.start()
        snapshot=(ctypes.c_uint64*3)();seen=[];last_phase=None;phase_max={}
        while thread.is_alive():
            progress(snapshot);phase,done,total=map(int,snapshot)
            if phase!=last_phase:
                seen.append([phase,round(time.monotonic()-accepted,3),done,total]);last_phase=phase
            if phase in (3,5):
                assert done<=total,(phase,done,total)
                assert total==size,(phase,done,total,size)
                phase_max[phase]=max(phase_max.get(phase,0),done)
            if time.monotonic()-accepted>600:
                cancel();raise TimeoutError("QA transfer deadline exceeded")
            time.sleep(.015)
        thread.join();finished=time.monotonic()
        assert "data" in result,result
        out,err=proc.communicate(timeout=30)
        assert proc.returncode==0,(out,err)
        sent=json.loads(out)["data"];received=result["data"]
        assert sent["bytes"]==size and received["bytes"]==size and received["count"]==1,(sent,received)
        dest=Path(received["directory"])/name
        assert dest.resolve().is_relative_to(receiver.resolve()),dest
        assert dest.stat().st_size==size and sha(dest)==expected,"Independent SHA-256 mismatch"
        assert not list(receiver.rglob("*.partial")),"Staging leak"
        assert 3 in phase_max and 5 in phase_max,seen
        print(json.dumps({"status":"PASS","scope":"PC-only actual direct offer TCP/TLS","label":label,"bytes":size,"prepare_s":round(prepared-t0,3),"offer_s":round(accepted-prepared,3),"accept_to_verified_s":round(finished-accepted,3),"end_to_end_mib_s":round(size/1048576/(finished-accepted),2),"phases":seen,"phase_max_bytes":phase_max,"sha256":expected}),flush=True)
        dest.unlink()
    finally:
        if thread and thread.is_alive():
            cancel();thread.join(30)
        if proc and proc.poll() is None:
            proc.terminate();proc.wait(timeout=10)
        request(receiver,{"op":"presence_stop"})

if __name__=="__main__":
    if sys.argv[1]=="--worker":
        worker(Path(sys.argv[2]),json.loads(sys.argv[3]))
    else:
        p=argparse.ArgumentParser();p.add_argument("--host",required=True);p.add_argument("--sizes",nargs="+",type=int,default=[1024,2048]);a=p.parse_args()
        assert all(1<=x<=2048 for x in a.sizes)
        assert shutil.disk_usage(ROOT).free>8*1024**3,"Insufficient QA disk headroom"
        with tempfile.TemporaryDirectory(prefix="sendnear-large-qa-",dir=ROOT/"tooling") as tmp:
            root=Path(tmp)
            for mib in a.sizes:
                size=mib*1048576;source=root/f"fixture-{mib}.bin";expected=fixture(source,size)
                for direction in ("A-to-B","B-to-A"):
                    sub=root/f"{mib}-{direction}";sub.mkdir();left=sub/"A";right=sub/"B";left.mkdir();right.mkdir()
                    sender,receiver=(left,right) if direction=="A-to-B" else (right,left)
                    trial(root,sender,receiver,source,size,expected,a.host,direction)
                source.unlink()
        print("PASS all requested isolated large-file trials; unique QA workspace removed",flush=True)
