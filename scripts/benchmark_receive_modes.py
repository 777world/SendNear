"""Matched single-file receiver-mode benchmark on isolated same-PC endpoints.

Measures preparation, offer/approval, accept-to-publish and independent SHA-256
separately. This is not a physical network or LocalSend comparison.
"""
import argparse, json, tempfile, threading, time, statistics
from pathlib import Path
from test_beta_discovery import ROOT, request, sha
from test_parallel_transfer_qa import Receiver

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--fixture",required=True,type=Path)
    p.add_argument("--trials",type=int,default=3)
    args=p.parse_args()
    fixture=args.fixture.resolve(strict=True)
    size=fixture.stat().st_size
    assert size==1073741824,"Expected exactly 1 GiB synthetic fixture"
    assert 1<=args.trials<=5
    expected=sha(fixture)
    rows=[]
    with tempfile.TemporaryDirectory(prefix="mode-bench-",dir=ROOT/"verification") as tmp:
        base=Path(tmp); a,b=base/"sender",base/"receiver"; a.mkdir();b.mkdir()
        host=request(a,{"op":"local_addresses"})["addresses"][0]
        peer=Receiver(b,host)
        try:
            for i in range(args.trials):
                modes=["secure_storage","fast_transfer"] if i%2==0 else ["fast_transfer","secure_storage"]
                for mode in modes:
                    name=f"fixture-{i}-{mode}.bin"
                    files=[{"name":name,"path":str(fixture)}]
                    t0=time.perf_counter()
                    prep=request(a,{"op":"offer_prepare","card":peer.card,"files":files})
                    t1=time.perf_counter()
                    sent={}
                    def send():
                        try:
                            sent["data"]=request(a,{"op":"offer_send","card":peer.card,"address":peer.address,"name":"Mode benchmark","session":prep["session"],"files":files,"direct":True})
                        except Exception as e:sent["error"]=str(e)
                        finally:sent["done"]=time.perf_counter()
                    t=threading.Thread(target=send,daemon=True);t.start()
                    deadline=time.monotonic()+30;offer=None
                    while time.monotonic()<deadline and t.is_alive():
                        offer=next((o for o in peer.call({"op":"offer_inbox"})["offers"] if o["session"]==prep["session"]),None)
                        if offer:break
                        time.sleep(.025)
                    assert offer,sent
                    accept=time.perf_counter()
                    recv=peer.call({"op":"offer_accept","offer":offer,"quick":False,"receive_durability":mode})
                    published=time.perf_counter();t.join(30)
                    assert not t.is_alive() and "error" not in sent,sent
                    assert recv["storage_verification"]==mode and recv["count"]==sent["data"]["count"]==1
                    dest=Path(recv["directory"])/name
                    assert dest.resolve().is_relative_to(b.resolve())
                    assert dest.stat().st_size==size and sha(dest)==expected
                    assert not list(b.rglob("*.partial"))
                    row={"mode":mode,"trial":i+1,"bytes":size,"prepare_s":t1-t0,"offer_s":accept-t1,"accept_to_complete_s":max(published,sent["done"])-accept,"total_s":max(published,sent["done"])-t0,"sha256_match":True}
                    rows.append(row);print(json.dumps(row),flush=True)
                    dest.unlink();dest.parent.rmdir()
        finally:peer.close()
    summary={m:{k:statistics.mean(r[k] for r in rows if r["mode"]==m) for k in ["prepare_s","offer_s","accept_to_complete_s","total_s"]} for m in ["fast_transfer","secure_storage"]}
    print("MEAN "+json.dumps(summary),flush=True)
    evidence=ROOT/"verification"/"receive-mode-1gib-local.json"
    if evidence.exists():evidence=ROOT/"verification"/f"receive-mode-1gib-local-{time.time_ns()}.json"
    evidence.write_text(json.dumps({"scope":"same PC; authenticated TLS; not a LocalSend comparison","trials":rows,"means":summary},indent=2),encoding="utf-8")
if __name__=="__main__":main()
