"""Real two-recipient parallel native send and isolation QA (Windows, private LAN)."""
from __future__ import annotations
import argparse
import ctypes
import json
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from test_beta_discovery import ROOT, DLL, request, sha

def worker(root):
    for line in sys.stdin:
        try:
            data=request(root,json.loads(line))
            print(json.dumps({"ok":True,"data":data}),flush=True)
        except Exception as e:
            print(json.dumps({"ok":False,"error":str(e)}),flush=True)

class Receiver:
    def __init__(self,root,host):
        self.root=root
        self.proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(root)],
                                   stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
        try:
            self.card=self.call({"op":"identity"})["card"]
            with socket.socket() as sock:
                sock.bind((host,0)); self.port=sock.getsockname()[1]
            self.address=f"{host}:{self.port}"
            self.call({"op":"presence_start","name":"Parallel QA receiver","port":self.port})
        except BaseException:
            self.close(); raise
    def call(self,req):
        assert self.proc.stdin and self.proc.stdout
        self.proc.stdin.write(json.dumps(req)+"\n");self.proc.stdin.flush()
        line=self.proc.stdout.readline()
        if not line:raise RuntimeError("Receiver worker exited")
        result=json.loads(line)
        if not result["ok"]:raise RuntimeError(result["error"])
        return result["data"]
    def close(self):
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait(timeout=5)
        for stream in (self.proc.stdin,self.proc.stdout):
            if stream:stream.close()

def reject(root,req):
    try:request(root,req)
    except RuntimeError:return
    raise AssertionError("Invalid request accepted")

def make_offer(root,receiver,label,size):
    source=root/(label+".bin")
    source.write_bytes((label.encode()*((size//len(label))+1))[:size])
    files=[{"path":str(source),"name":source.name}]
    prep=request(root,{"op":"offer_prepare","card":receiver.card,"files":files})
    return {"op":"offer_send","card":receiver.card,"address":receiver.address,
            "name":"Parallel QA sender","session":prep["session"],"files":files,"direct":True}

def command(*offers):
    return {"op":"parallel_send","requests":[json.dumps(o) for o in offers]}

def trial(root,other,receivers,cancel_first):
    a,b=receivers
    label="cancel" if cancel_first else "both"
    offers=[make_offer(root,a,label+"-a",128*1024),make_offer(root,b,label+"-b",512*1024)]
    result=[];errors=[]
    def send():
        try:result.append(request(root,command(*offers)))
        except Exception as e:errors.append(str(e))
    sender=threading.Thread(target=send,daemon=True)
    sender.start()
    ids=[]
    try:
        deadline=time.monotonic()+12
        pending={}
        rows=[]
        while time.monotonic()<deadline and sender.is_alive():
            rows=request(root,{"op":"transfer_active_list"})["transfers"]
            for i,receiver in enumerate(receivers):
                found=next((x for x in receiver.call({"op":"offer_inbox"})["offers"]
                            if x["session"]==offers[i]["session"]),None)
                if found:pending[i]=found
            if len(pending)==2 and len(rows)==2 and all(x["phase"]==1 for x in rows):break
            time.sleep(.05)
        assert len(pending)==len(rows)==2, (pending,rows,errors)
        by_session={row["session"]:row for row in rows}
        ids=[by_session[o["session"]]["id"] for o in offers]
        assert len(set(ids))==2
        assert [by_session[o["session"]]["total_bytes"] for o in offers]==[128*1024,512*1024]
        assert request(other,{"op":"transfer_active_list"})["transfers"]==[]
        assert request(root,{"op":"transfer_active"})["transfer"] is None
        assert ctypes.CDLL(str(DLL)).sendnear_cancel()!=0,"Legacy cancellation must not select a parallel job"
        assert not request(other,{"op":"transfer_cancel","id":ids[0]})["cancel_requested"]
        reject(root,{"op":"queue_recover"})
        for r,o in zip(receivers,offers):
            assert not any(r.root.rglob(o["files"][0]["name"]))
        if cancel_first:
            assert request(root,{"op":"transfer_cancel","id":ids[0]})["cancel_requested"]
        # Separate receiver processes may accept independently.
        accepted={}; receive_errors=[]
        def accept(i):
            try:accepted[i]=receivers[i].call({"op":"offer_accept","offer":pending[i]})
            except Exception as e:receive_errors.append(str(e))
        threads=[threading.Thread(target=accept,args=(i,),daemon=True) for i in ([1] if cancel_first else [0,1])]
        for t in threads:t.start()
        for t in threads:t.join(25)
        assert all(not t.is_alive() for t in threads) and not receive_errors,receive_errors
        sender.join(25)
        assert not sender.is_alive() and not errors,errors
        states={x["id"]:x["state"] for x in result[0]["transfers"]}
        assert states=={ids[0]:"cancelled" if cancel_first else "completed",ids[1]:"completed"},states
        for i,response in accepted.items():
            name=offers[i]["files"][0]["name"]
            assert sha(Path(response["directory"])/name)==sha(root/name)
        if cancel_first:
            assert not any(a.root.rglob(offers[0]["files"][0]["name"]))
        history={x["id"]:x["state"] for x in request(root,{"op":"transfer_history","limit":10})["attempts"]}
        assert all(history[k]==v for k,v in states.items())
        assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
        print("PASS "+("one cancellation does not interrupt the other transfer" if cancel_first else
                      "two overlapping authenticated sessions, independent progress, exact SHA-256 and durable outcomes"),flush=True)
    finally:
        if sender.is_alive():
            for row in request(root,{"op":"transfer_active_list"})["transfers"]:
                request(root,{"op":"transfer_cancel","id":row["id"]})
            sender.join(10)

def main():
    with tempfile.TemporaryDirectory(prefix="parallel-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);root=base/"sender";other=base/"other";root.mkdir();other.mkdir()
        request(root,{"op":"identity"})
        addresses=request(root,{"op":"local_addresses"})["addresses"]
        parser=argparse.ArgumentParser();parser.add_argument("--host",default=None)
        parser.add_argument("--portable",action="store_true",help="No LAN listeners; validate admission and failed outcomes")
        args=parser.parse_args()
        if args.portable:
            from types import SimpleNamespace
            peers=[]
            for name in ("portable-a","portable-b"):
                path=base/name;path.mkdir()
                peers.append(SimpleNamespace(card=request(path,{"op":"identity"})["card"],address="127.0.0.1:45843"))
            a,b=peers
            first=make_offer(root,a,"portable-a",17)
            second=make_offer(root,b,"portable-b",33)
            reject(root,command(first))
            reject(root,command(first,first))
            reject(root,command(first,first,second))
            reject(root,command(first,dict(second,direct=False)))
            data=request(root,command(first,second))["transfers"]
            assert len(data)==2 and len({x["id"] for x in data})==2
            assert all(x["state"]=="failed" and "local network" in x["error"] for x in data)
            history=request(root,{"op":"transfer_history","limit":2})["attempts"]
            assert {x["id"]:x["state"] for x in history}=={x["id"]:"failed" for x in data}
            assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
            print("PASS portable admission, two independent failed attempts and cleanup",flush=True)
            return
        host=args.host or (addresses[0] if addresses else None)
        if not host or host not in addresses:raise RuntimeError("No attached private IPv4 address")
        receivers=[]
        try:
            for name in ("first","second"):
                path=base/name;path.mkdir();receivers.append(Receiver(path,host))
            a,b=receivers
            offer=make_offer(root,a,"invalid",17)
            reject(root,command(offer))
            reject(root,command(offer,offer))
            reject(root,command(offer,offer,offer))
            reject(root,command(offer,dict(offer,card=b.card,direct=False)))
            assert request(root,{"op":"transfer_active_list"})["transfers"]==[]
            print("PASS bounded admission and distinct recipient/session validation",flush=True)
            trial(root,other,receivers,False)
            trial(root,other,receivers,True)
        finally:
            for receiver in receivers:receiver.close()

if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--worker":worker(Path(sys.argv[2]))
    else:main()
