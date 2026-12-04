"""Actual direct TCP/TLS offer tests: latency, cancel, decline, bulk and nested names.
Runs isolated temporary identities; does not change the live app or user files.
"""
import argparse, ctypes, json, os, socket, subprocess, sys, tempfile, threading, time
from pathlib import Path
from test_beta_discovery import ROOT,DLL,request,sha
def worker(root,req):
    result={}
    def run():
        try:result["data"]=request(root,req)
        except Exception as e:result["error"]=str(e)
    t=threading.Thread(target=run);t.start()
    for line in sys.stdin:
        if line.strip()=="cancel":
            f=ctypes.CDLL(str(DLL)).sendnear_cancel;f.restype=ctypes.c_int
            print(json.dumps({"cancel":f()}),flush=True)
        if line.strip()=="result":
            t.join(25);print(json.dumps(result),flush=True);break
    t.join(30)
def trial(a,b,host):
    ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
    with socket.socket() as sock:sock.bind((host,0));port=sock.getsockname()[1]
    request(b,{"op":"presence_start","name":"QA receiver","port":port})
    try:
        f=a/"fixture.bin";f.write_bytes(os.urandom(8*1024*1024))
        g=a/"second.txt";g.write_text("nested test",encoding="utf-8")
        files=[{"path":str(f),"name":"Album/Nested/fixture.bin"},{"path":str(g),"name":"Album/second.txt"}]
        for mode in ("cancel","decline","receive"):
            prep=request(a,{"op":"offer_prepare","card":bi["card"],"files":files})
            q={"op":"offer_send","card":bi["card"],"address":f"{host}:{port}","session":prep["session"],"name":"QA sender","files":files,"direct":True}
            start=time.perf_counter()
            proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(a),json.dumps(q)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
            def send(v):proc.stdin.write(v+"\n");proc.stdin.flush()
            try:
                end=time.monotonic()+10;offer=None
                while time.monotonic()<end:
                    offer=next((v for v in request(b,{"op":"offer_inbox"})["offers"] if v["session"]==prep["session"]),None)
                    if offer:break
                    time.sleep(.025)
                assert offer,"direct push was not received"
                latency=(time.perf_counter()-start)*1000
                print(f"PASS direct inbox {mode}: {latency:.0f} ms including sender process startup",flush=True)
                if mode=="cancel":
                    send("cancel");assert json.loads(proc.stdout.readline())["cancel"]==0
                elif mode=="decline":
                    request(b,{"op":"offer_decline","offer":offer})
                else:
                    received=request(b,{"op":"offer_accept","offer":offer,"quick":False})
                    assert received["count"]==2
                    for item in files:assert sha(Path(received["directory"])/item["name"])==sha(Path(item["path"]))
                send("result");res=json.loads(proc.stdout.readline());proc.wait(timeout=30)
                if mode=="cancel":assert res.get("error")=="Transfer cancelled",res
                elif mode=="decline":assert "declined" in res.get("error","").lower(),res
                else:assert res["data"]["count"]==2,res
                assert not any(v["session"]==prep["session"] for v in request(b,{"op":"offer_inbox"})["offers"])
                print("PASS",mode,"finished and inbox cleared",flush=True)
            finally:
                if proc.poll() is None:proc.kill();proc.wait(timeout=5)
        # Cancel an in-flight receiver after real payload bytes have arrived.
        large=a/"large.bin"
        with large.open("wb") as stream:
            block=os.urandom(1024*1024)
            for _ in range(128):stream.write(block)
        files=[{"path":str(large),"name":"large.bin"}]
        prep=request(a,{"op":"offer_prepare","card":bi["card"],"files":files})
        q={"op":"offer_send","card":bi["card"],"address":f"{host}:{port}","session":prep["session"],"name":"QA sender","files":files,"direct":True}
        proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(a),json.dumps(q)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        receive={}
        try:
            deadline=time.monotonic()+10;offer=None
            while time.monotonic()<deadline:
                offer=next((v for v in request(b,{"op":"offer_inbox"})["offers"] if v["session"]==prep["session"]),None)
                if offer:break
                time.sleep(.025)
            assert offer
            def accept():
                try:receive["data"]=request(b,{"op":"offer_accept","offer":offer,"quick":False})
                except Exception as e:receive["error"]=str(e)
            thread=threading.Thread(target=accept);thread.start()
            dll=ctypes.CDLL(str(DLL));progress=dll.sendnear_progress;progress.argtypes=[ctypes.POINTER(ctypes.c_uint64)];progress.restype=ctypes.c_int
            snapshot=(ctypes.c_uint64*3)();deadline=time.monotonic()+15;cancelled=False
            while time.monotonic()<deadline and thread.is_alive():
                progress(snapshot)
                if snapshot[0]==3 and 0<snapshot[1]<snapshot[2]:
                    dll.sendnear_cancel.restype=ctypes.c_int;assert dll.sendnear_cancel()==0;cancelled=True;break
                time.sleep(.002)
            assert cancelled,"could not observe active payload"
            print("PASS receiver cancellation requested after",snapshot[1],"bytes",flush=True)
            thread.join(15);assert receive.get("error")=="Transfer cancelled",receive
            proc.stdin.write("result\n");proc.stdin.flush()
            res=json.loads(proc.stdout.readline());proc.wait(timeout=30);assert "error" in res,res
            assert not list((b/"received").rglob("large.bin"))
            assert not list((b/"received").rglob("*.partial"))
            print("PASS active cancellation propagated to sender; no partial or completed target file",flush=True)
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
        assert len(list((b/"received").rglob("*.bin")))==1
        print("PASS nested multi-file transfer SHA-256; cancelled and declined requests published no files",flush=True)
    finally:request(b,{"op":"presence_stop"})
if __name__=="__main__":
    if sys.argv[1]=="--worker":worker(Path(sys.argv[2]),json.loads(sys.argv[3]))
    else:
        p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
        with tempfile.TemporaryDirectory(prefix="instant-qa-",dir=ROOT) as t:
            a,b=(Path(t)/x for x in "ab");a.mkdir();b.mkdir();trial(a,b,args.host)
