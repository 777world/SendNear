"""RC29 physical QA receiver: sender-side native controls and exact terminal receipts.
Explicit approval via the phone's manifest review is required. No private file access.
"""
from __future__ import annotations
import json, re, subprocess, time, uuid
from pathlib import Path
from benchmark_rc22_phone import adb, verify_device, app_pid, PKG
from test_beta_discovery import ROOT, request, sha
from test_rc24_file_telemetry import Endpoint

def main():
    import argparse
    p=argparse.ArgumentParser();p.add_argument("--serial",required=True);a=p.parse_args()
    verify_device(a.serial)
    info=adb(a.serial,"shell","dumpsys","package",PKG)
    assert re.search(r"\bversionName=0\.12\.0-rc\.29\s*$",info,re.M)
    assert re.search(r"\bversionCode=29(?:\s|$)",info)
    assert any(PKG+"/" in s for s in adb(a.serial,"shell","dumpsys","activity","activities").splitlines() if "topResumedActivity=" in s)
    pid=app_pid(a.serial)
    ip=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",adb(a.serial,"shell","ip","-4","addr","show","wlan0")).group(1)
    addr=ip+":45843"
    tag=uuid.uuid4().hex[:8]
    root=ROOT/"verification"/("rc29-phone-"+tag);root.mkdir()
    request(root,{"op":"identity"})
    card=request(root,{"op":"fetch_identity","address":addr})["card"]
    fixture=(Path.home()/"Desktop/LocalSend-Benchmark/SendNear-Benchmark-1GiB.bin").resolve(strict=True)
    assert fixture.stat().st_size==1073741824
    files=[]
    # Prefix of the previously authorized synthetic benchmark fixture only.
    with fixture.open("rb") as source:
        for i,n in enumerate([128*1024*1024,128*1024*1024,4*1024*1024,4*1024*1024,0]):
            path=root/f"RC29-{tag}-{i+1}.bin"
            with path.open("wb") as out:
                for j in range(0,n,1024*1024):
                    b=source.read(min(1024*1024,n-j));assert len(b)==min(1024*1024,n-j);out.write(b)
            files.append({"name":path.name,"path":str(path)})
    ep=Endpoint(root)
    try:
        t=ep.submit({"op":"granular_send","card":card,"address":addr,"name":"RC29 Physical QA "+tag,"files":files})
        print("REVIEW_REQUIRED",tag,"RC29 Physical QA "+tag,"5 synthetic files",flush=True)
        (root/"review.json").write_text(json.dumps({"tag":tag,"names":[f["name"] for f in files]}))
        def view():
            if t.done():raise RuntimeError("Transfer ended before control test: "+str(t.result()))
            return ep.call({"op":"granular_view","offset":0})
        def wait(pred,seconds):
            deadline=time.monotonic()+seconds
            while time.monotonic()<deadline:
                page=view()
                if pred(page):return page
                time.sleep(.15)
            raise RuntimeError("Timed out waiting for verified row state")
        def action(page,index,op):
            r=page["files"][index]
            return ep.call({"op":"granular_action","id":page["id"],"index":index,"generation":r["generation"],"revision":r["revision"],"action":op})
        page=wait(lambda p:p.get("active") and len(p["files"])==5 and p["files"][2]["state"]=="queued" and p["files"][3]["state"]=="queued",55)
        action(page,2,"pause")
        page=wait(lambda p:p["files"][2]["state"]=="paused" and p["files"][3]["state"]=="queued",10)
        action(page,3,"cancel")
        print("PAUSED_3_CANCELLED_4",flush=True)
        page=wait(lambda p:p["files"][0]["state"]=="private_verified" and p["files"][1]["state"]=="private_verified" and p["files"][4]["state"]=="private_verified" and p["files"][2]["state"]=="paused",120)
        assert page["files"][3]["state"]=="cancelled"
        print("INDEPENDENT_COMPLETION_VERIFIED",flush=True)
        action(page,2,"resume")
        result=t.result(timeout=45)
        final=ep.call({"op":"granular_view","offset":0})
        assert not final["active"] and result["completed"]==4 and result["failed_lanes"]==0
        assert [r["state"] for r in final["files"]]==["private_verified","private_verified","private_verified","cancelled","private_verified"]
        assert app_pid(a.serial)==pid
        evidence={"scope":"physical Windows native sender to RC29 Android QA; WLAN; authenticated native publication receipts, not independently read private storage","result":result,"rows":final["files"],"source_sha256":{f["name"]:sha(Path(f["path"])) for f in files}}
        (root/"result.json").write_text(json.dumps(evidence,indent=2))
        print("PASS_PHYSICAL_RC29",root,flush=True)
    finally:ep.close()
if __name__=="__main__":main()
