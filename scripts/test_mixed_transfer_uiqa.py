"""Native UI mixed exchange: explicit approval, two independent directions."""
import json,socket,threading,time,subprocess,sys
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver
def main():
    subprocess.run([sys.executable,str(ROOT/"scripts/seed_transfer_center_uiqa.py"),"Light"],check=True,cwd=ROOT)
    state=json.loads((ROOT/"tooling/uiqa-current.json").read_text())
    base=Path(state["base"]);root=Path(state["root"]);own=request(root,{"op":"identity"})
    host=request(root,{"op":"local_addresses"})["addresses"][0]
    with socket.socket() as s:s.bind((host,0));port=s.getsockname()[1]
    (root/"visibility.txt").write_text("true")
    (root/"control-port.txt").write_text(str(port))
    peers=[];proc=None;threads=[];results=[];errors=[]
    source=root/"received"/("a"*32)/"sample-package.apk"
    incoming=base/"incoming.txt";incoming.write_bytes(b"mixed explicit incoming fixture")
    try:
        for i,name in enumerate(("UIQA Mix target","UIQA Mix source")):
            p=base/f"mixed-{i}";p.mkdir();rx=Receiver(p,host);peers.append(rx)
            rx.call({"op":"presence_start","name":name,"port":rx.port})
        target,sender=peers
        proc=subprocess.Popen(["powershell.exe","-NoProfile","-File",str(ROOT/"scripts/Test-MixedTransferUi.ps1"),"-Root",str(ROOT)],cwd=ROOT)
        deadline=time.monotonic()+35
        while not (base/"ready").exists() and time.monotonic()<deadline and proc.poll() is None:time.sleep(.1)
        assert (base/"ready").exists(),"UI selection not ready"
        files=[{"path":str(incoming),"name":incoming.name}]
        prep=sender.call({"op":"offer_prepare","card":own["card"],"files":files})
        # UI test verifies the full code displayed by the actual incoming offer.
        (base/"expected-code.txt").write_text(prep["code"])
        def receive_outgoing():
            try:
                deadline=time.monotonic()+35
                while time.monotonic()<deadline:
                    matches=[o for o in target.call({"op":"offer_inbox"})["offers"] if o["sender"]==own["fingerprint"] and o["bytes"]==source.stat().st_size and o["count"]==1]
                    if matches:
                        time.sleep(2)
                        result=target.call({"op":"offer_accept","offer":matches[0]})
                        assert sha(Path(result["directory"])/source.name)==sha(source)
                        results.append("outgoing");return
                    time.sleep(.1)
                raise RuntimeError("Outgoing offer absent")
            except Exception as e:errors.append(str(e))
        def send_incoming():
            try:
                result=sender.call({"op":"offer_send","card":own["card"],"address":f"{host}:{port}","name":"UIQA Mix source","session":prep["session"],"files":files,"direct":True})
                assert result["count"]==1
                results.append("incoming")
            except Exception as e:errors.append(str(e))
        threads=[threading.Thread(target=f,daemon=True) for f in (receive_outgoing,send_incoming)]
        for t in threads:t.start()
        assert proc.wait(timeout=65)==0
        for t in threads:t.join(5)
        assert set(results)=={"incoming","outgoing"} and not errors,(results,errors)
        matches=[p for p in (root/"received").rglob(incoming.name)]
        assert len(matches)==1 and sha(matches[0])==sha(incoming)
        rows=request(root,{"op":"transfer_history","limit":10})["attempts"]
        assert any(r["direction"]=="send" and r["state"]=="completed" for r in rows)
        assert any(r["direction"]=="receive" and r["state"]=="completed" for r in rows)
        print("PASS actual mixed UI consent, both directions SHA-256, retained verified inbox and lifecycle",flush=True)
    finally:
        if proc and proc.poll() is None:proc.terminate();proc.wait(timeout=5)
        for rx in peers:
            if rx.proc.poll() is None:
                if all(not t.is_alive() for t in threads):
                    try:rx.call({"op":"presence_stop"})
                    except Exception:pass
                rx.close()
if __name__=="__main__":main()
