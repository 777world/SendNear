"""Native Windows UI two-recipient QA. No live user profile or personal files."""
import json,threading,time,subprocess,sys
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver
def main():
    subprocess.run([sys.executable,str(ROOT/"scripts/seed_transfer_center_uiqa.py"),"Dark"],check=True,cwd=ROOT)
    state=json.loads((ROOT/"tooling/uiqa-current.json").read_text())
    base=Path(state["base"]);root=Path(state["root"])
    host=request(root,{"op":"local_addresses"})["addresses"][0]
    peers=[];proc=None;accepted=[];errors=[]
    source=root/"received"/("a"*32)/"sample-package.apk"
    try:
        for i in range(2):
            p=base/f"parallel-{i}";p.mkdir();rx=Receiver(p,host);peers.append(rx)
            name=f"UIQA Recipient {i+1}"
            rx.call({"op":"presence_start","name":name,"port":rx.port})
            id=rx.call({"op":"inspect_card","card":rx.card})["id"]
            state[f"recipient{i+1}"]=name+" · "+id[:8]
        (ROOT/"tooling/uiqa-current.json").write_text(json.dumps(state))
        own=request(root,{"op":"identity"})["fingerprint"]
        def accept(rx):
            try:
                deadline=time.monotonic()+55
                while time.monotonic()<deadline:
                    matches=[o for o in rx.call({"op":"offer_inbox"})["offers"] if o["sender"]==own and o["bytes"]==source.stat().st_size and o["count"]==1]
                    if matches:
                        # Keep both offers live for the UI to render, then accept.
                        time.sleep(3)
                        result=rx.call({"op":"offer_accept","offer":matches[0]})
                        assert sha(Path(result["directory"])/source.name)==sha(source)
                        accepted.append(rx.address);return
                    time.sleep(.1)
                raise RuntimeError("Expected offer did not arrive")
            except Exception as e:errors.append(str(e))
        threads=[threading.Thread(target=accept,args=(rx,),daemon=True) for rx in peers]
        for t in threads:t.start()
        proc=subprocess.Popen(["powershell.exe","-NoProfile","-File",str(ROOT/"scripts/Test-ConcurrentSendUi.ps1"),"-Root",str(ROOT)],cwd=ROOT)
        assert proc.wait(timeout=70)==0
        for t in threads:t.join(5)
        assert len(accepted)==2 and not errors,(accepted,errors)
        history=request(root,{"op":"transfer_history","limit":10})["attempts"]
        assert sum(row["state"]=="completed" and row["direction"]=="send" for row in history)==2,history
        print("PASS UI two-recipient encrypted transfers, distinct live cards, both SHA-256 checks and durable outcomes",flush=True)
    finally:
        if proc and proc.poll() is None:proc.terminate();proc.wait(timeout=5)
        for rx in peers:
            if rx.proc.poll() is None:
                if all(not t.is_alive() for t in locals().get("threads",[])):
                    try:rx.call({"op":"presence_stop"})
                    except Exception:pass
                rx.close()
if __name__=="__main__":main()
