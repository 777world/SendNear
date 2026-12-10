"""Native resource policy QA and matched previous/current TLS loopback benchmark."""
from __future__ import annotations
import argparse
import json
import os
from pathlib import Path
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import test_beta_discovery as native
from test_parallel_transfer_qa import Receiver,make_offer,command

ROOT=native.ROOT
CURRENT=native.DLL
SCRIPT=Path(__file__).resolve()
MIB=1024*1024

def benchmark(old,new,runs):
    results={}
    with tempfile.TemporaryDirectory(prefix="resource-bench-",dir=ROOT/"verification") as tmp:
        base=Path(tmp)
        fixture=base/"fixtures";fixture.mkdir()
        large=fixture/"large.bin"
        with large.open("wb") as f:
            for _ in range(256):f.write(os.urandom(MIB))
            f.write(b"tail")
        small=[]
        for i in range(32):
            p=fixture/f"small-{i:02}.bin";p.write_bytes(os.urandom(4096+i*19));small.append(p)
        for label,files in (("large",[large]),("small32",small)):
            timings={"previous":[],"adaptive":[]}
            expected={p.name:native.sha(p) for p in files}
            for i in range(runs):
                for version,dll in ([("previous",old),("adaptive",new)] if i%2==0 else [("adaptive",new),("previous",old)]):
                    with tempfile.TemporaryDirectory(prefix="trial-",dir=base) as trial:
                        root=Path(trial);a=root/"sender";b=root/"receiver";a.mkdir();b.mkdir()
                        native.DLL=dll
                        ai=native.request(a,{"op":"identity"});bi=native.request(b,{"op":"identity"})
                        native.request(a,{"op":"pair","card":bi["card"]});native.request(b,{"op":"pair","card":ai["card"]})
                        with socket.socket() as sock:
                            sock.bind(("127.0.0.1",0));addr=f"127.0.0.1:{sock.getsockname()[1]}"
                        receive={"op":"receive","listen":True,"address":addr}
                        rx=subprocess.Popen([sys.executable,str(ROOT/"scripts/test_manifest_compatibility.py"),"--worker",str(dll),str(b),json.dumps(receive)],
                                            stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
                        try:
                            time.sleep(.5)
                            before=time.perf_counter()
                            tx=native.request(a,{"op":"send","listen":False,"address":addr,
                                                 "files":[{"name":p.name,"path":str(p)} for p in files]})
                            out,err=rx.communicate(timeout=60)
                            elapsed=time.perf_counter()-before
                            assert rx.returncode==0,(out,err)
                            received=json.loads(out)
                            assert tx["count"]==received["count"]==len(files)
                            dest=Path(received["directory"])
                            assert all(native.sha(dest/name)==h for name,h in expected.items())
                            timings[version].append(elapsed)
                            print(f"BENCH {label} {version} run={i+1} seconds={elapsed:.6f}",flush=True)
                        finally:
                            if rx.poll() is None:rx.kill();rx.wait(timeout=5)
            med={k:statistics.median(v) for k,v in timings.items()}
            results[label]={"seconds":med,"change_percent":(med["adaptive"]/med["previous"]-1)*100,"raw":timings}
        print("BENCH_RESULTS "+json.dumps(results),flush=True)
    native.DLL=CURRENT

def qa():
    # Process-local environment only; no system configuration changes.
    os.environ["SENDNEAR_STREAM_KIB_PER_SECOND"]="8192"
    with tempfile.TemporaryDirectory(prefix="resource-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);root=base/"sender";root.mkdir()
        native.request(root,{"op":"identity"})
        host=native.request(root,{"op":"local_addresses"})["addresses"][0]
        receivers=[]
        try:
            for name in ("a","b"):
                p=base/name;p.mkdir();receivers.append(Receiver(p,host))
            offers=[make_offer(root,r,f"resource-{i}",20*MIB) for i,r in enumerate(receivers)]
            result=[];errors=[]
            def send():
                try:result.append(native.request(root,command(*offers)))
                except Exception as e:errors.append(str(e))
            sender=threading.Thread(target=send,daemon=True);sender.start()
            pending={}
            accepted={};receive_errors=[]
            try:
                deadline=time.monotonic()+15
                while sender.is_alive() and time.monotonic()<deadline:
                    for i,r in enumerate(receivers):
                        found=next((o for o in r.call({"op":"offer_inbox"})["offers"] if o["session"]==offers[i]["session"]),None)
                        if found:pending[i]=found
                    if len(pending)==2:break
                    time.sleep(.02)
                assert len(pending)==2,errors
                rows=native.request(root,{"op":"transfer_active_list"})["transfers"]
                assert len(rows)==2 and all(r["stream_rate_bytes_per_second"]==4*MIB for r in rows),rows
                def accept(i):
                    try:accepted[i]=receivers[i].call({"op":"offer_accept","offer":pending[i]})
                    except Exception as e:receive_errors.append(str(e))
                threads=[threading.Thread(target=accept,args=(i,),daemon=True) for i in range(2)]
                start=time.monotonic()
                for thread in threads:thread.start()
                peaks={};overlap=False
                deadline=start+30
                while sender.is_alive() and time.monotonic()<deadline:
                    rows=native.request(root,{"op":"transfer_active_list"})["transfers"]
                    streaming=[r for r in rows if r["stream_buffer_bytes"]>0]
                    if len(streaming)==2:overlap=True
                    assert sum(r["stream_buffer_bytes"] for r in rows)<=2*MIB,rows
                    for r in streaming:
                        assert r["stream_block_bytes"]<=512*1024 and r["stream_buffer_bytes"]<=MIB,r
                        peaks[r["id"]]=max(peaks.get(r["id"],0),r["stream_buffer_bytes"])
                    time.sleep(.01)
                sender.join(5)
                for thread in threads:thread.join(5)
                elapsed=time.monotonic()-start
                assert not sender.is_alive() and not errors and not receive_errors, (errors,receive_errors)
                assert overlap and len(peaks)==2 and all(v==MIB for v in peaks.values()),peaks
                assert elapsed>=4.8,elapsed
                assert all(x["state"]=="completed" for x in result[0]["transfers"])
                for i,r in enumerate(receivers):
                    f=offers[i]["files"][0]
                    assert native.sha(Path(accepted[i]["directory"])/f["name"])==native.sha(Path(f["path"]))
                print(f"PASS concurrent 20 MiB + 20 MiB; 1 MiB explicit buffers each, 2 MiB combined; 4 MiB/s per-session cap; {elapsed:.2f}s, SHA-256 identical",flush=True)
            finally:
                if sender.is_alive():
                    for row in native.request(root,{"op":"transfer_active_list"})["transfers"]:
                        native.request(root,{"op":"transfer_cancel","id":row["id"]})
                    sender.join(10)
        finally:
            for r in receivers:r.close()

def portable():
    os.environ["SENDNEAR_STREAM_KIB_PER_SECOND"]="1024"
    with tempfile.TemporaryDirectory(prefix="resource-portable-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);a=base/"sender";b=base/"receiver";a.mkdir();b.mkdir()
        ai=native.request(a,{"op":"identity"});bi=native.request(b,{"op":"identity"})
        native.request(a,{"op":"pair","card":bi["card"]});native.request(b,{"op":"pair","card":ai["card"]})
        source=a/"fixture.bin";source.write_bytes(os.urandom(2*MIB+17))
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0));addr=f"127.0.0.1:{sock.getsockname()[1]}"
        rx=subprocess.Popen([sys.executable,str(ROOT/"scripts/test_manifest_compatibility.py"),"--worker",str(CURRENT),str(b),json.dumps({"op":"receive","listen":True,"address":addr})],
                            stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            time.sleep(.5)
            start=time.monotonic()
            result=[];errors=[]
            def send():
                try:result.append(native.request(a,{"op":"send","listen":False,"address":addr,"files":[{"name":source.name,"path":str(source)}]}))
                except Exception as e:errors.append(str(e))
            thread=threading.Thread(target=send,daemon=True);thread.start()
            peak=0
            while thread.is_alive() and time.monotonic()-start<20:
                active=native.request(a,{"op":"transfer_active"})["transfer"]
                if active:
                    assert active["stream_rate_bytes_per_second"]==MIB
                    peak=max(peak,active["stream_buffer_bytes"])
                    assert active["stream_buffer_bytes"]<=2*MIB
                time.sleep(.01)
            thread.join(5)
            out,err=rx.communicate(timeout=15)
            elapsed=time.monotonic()-start
            assert not thread.is_alive() and not errors and rx.returncode==0,(errors,out,err)
            assert peak>0 and elapsed>=1.95,(peak,elapsed)
            received=json.loads(out)
            assert result[0]["count"]==received["count"]==1
            assert native.sha(source)==native.sha(Path(received["directory"])/source.name)
            print(f"PASS portable paced TLS stream, {peak} buffer bytes, {elapsed:.2f}s, exact SHA-256",flush=True)
        finally:
            if rx.poll() is None:rx.kill();rx.wait(timeout=5)

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--bench",action="store_true")
    p.add_argument("--portable",action="store_true")
    p.add_argument("--old",type=Path,default=ROOT/"dist/SendNear-local-large-folder-win-x64/sendnear_engine.dll")
    p.add_argument("--runs",type=int,default=3)
    args=p.parse_args()
    if args.bench:
        if not 1<=args.runs<=5:p.error("runs must be 1..5")
        os.environ.pop("SENDNEAR_STREAM_KIB_PER_SECOND",None)
        benchmark(args.old.resolve(strict=True),CURRENT,args.runs)
    elif args.portable:portable()
    else:qa()

if __name__=="__main__":main()
