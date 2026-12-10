"""Same-device-class Windows LAN tests and authenticated candidate failover."""
from __future__ import annotations
import socket,tempfile,threading,time
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver

def trial(sender,receiver,wrong,host,tag):
    with socket.socket() as closed:
        closed.bind((host,0))
        stale=f"{host}:{closed.getsockname()[1]}"
        routes=[stale,wrong.address,receiver.address]
        probe=sender.call({"op":"device_probe","card":receiver.card,"addresses":routes})
        assert probe["connected"] and probe["address"]==receiver.address,probe
        assert not sender.call({"op":"device_probe","card":receiver.card,"addresses":routes[:2]})["connected"]
    fixtures=[]
    for name,contents in (("empty.txt",b""),("sample.apk",b"synthetic package filename; never executable"),("nested/note.txt",b"cross-device fixture")):
        f=sender.root/("fixture-"+Path(name).name);f.write_bytes(contents)
        fixtures.append({"name":name,"path":str(f)})
    prep=sender.call({"op":"offer_prepare","card":receiver.card,"files":fixtures})
    cmd={"op":"offer_send","card":receiver.card,"address":probe["address"],"name":"Cross-device QA",
         "session":prep["session"],"files":fixtures,"direct":True}
    result=[];errors=[]
    def send():
        try:result.append(sender.call(cmd))
        except Exception as exc:errors.append(str(exc))
    t=threading.Thread(target=send,daemon=True);t.start()
    try:
        deadline=time.monotonic()+12;offer=None
        while time.monotonic()<deadline:
            offer=next((o for o in receiver.call({"op":"offer_inbox"})["offers"] if o["session"]==prep["session"]),None)
            if offer:break
            time.sleep(.03)
        assert offer and offer["code"]==prep["code"],(offer,errors)
        assert not (receiver.root/"received").exists() or not any((receiver.root/"received").rglob("sample.apk"))
        r=receiver.call({"op":"offer_accept","offer":offer})
        t.join(20)
        assert not t.is_alive() and not errors and result[0]["count"]==r["count"]==3,(errors,result)
        for f in fixtures:assert sha(Path(r["directory"])/f["name"])==sha(Path(f["path"]))
        print(f"PASS {tag}: stale and wrong-identity candidates bypassed, explicit consent, nested/empty/package fixture hashes matched",flush=True)
    finally:
        if t.is_alive():
            sender.close();t.join(5)

def main():
    with tempfile.TemporaryDirectory(prefix="cross-device-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);p=base/"route";p.mkdir()
        host=request(p,{"op":"local_addresses"})["addresses"][0]
        peers=[]
        try:
            for name in ("pc-a","pc-b","wrong-peer"):
                p=base/name;p.mkdir();peers.append(Receiver(p,host))
            trial(peers[0],peers[1],peers[2],host,"PC A -> PC B")
            trial(peers[1],peers[0],peers[2],host,"PC B -> PC A")
        finally:
            for p in peers:
                if p.proc.poll() is None:p.close()
if __name__=="__main__":main()
