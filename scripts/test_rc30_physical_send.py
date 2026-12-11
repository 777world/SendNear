"""RC30 physical Android -> Windows native receiver acceptance.
Only uniquely named synthetic fixtures, exact manifest and device identity.
"""
from __future__ import annotations
import argparse, json, os, re, subprocess, time, uuid
from pathlib import Path
from test_beta_discovery import ROOT, request, sha
from test_rc24_file_telemetry import Endpoint
from benchmark_rc22_phone import adb, verify_device, ADB, PKG

def prepare(serial:str):
    verify_device(serial)
    tag=uuid.uuid4().hex[:8]
    root=ROOT/"verification"/("rc30-reverse-"+tag)
    root.mkdir()
    source=root/"fixtures";source.mkdir()
    dest="/sdcard/Download/SendNear-RC30-"+tag
    adb(serial,"shell","mkdir",dest)
    files=[]
    for i,n in enumerate([64*1024*1024,64*1024*1024,2*1024*1024,2*1024*1024,0]):
        path=source/f"RC30-{tag}-{i+1}.bin"
        with path.open("wb") as out:
            for off in range(0,n,1024*1024):
                out.write(os.urandom(min(n-off,1024*1024)))
        subprocess.run([str(ADB),"-s",serial,"push",str(path),dest+"/"+path.name],check=True,timeout=60)
        files.append({"name":path.name,"size":n,"sha256":sha(path)})
    (root/"fixture.json").write_text(json.dumps({"tag":tag,"device_folder":dest,"files":files},indent=2))
    print("PREPARED",root, dest,flush=True)

def receive(serial:str,root:Path):
    verify_device(serial)
    assert root.resolve().parent== (ROOT/"verification").resolve() and root.name.startswith("rc30-reverse-")
    fixture=json.loads((root/"fixture.json").read_text())
    files=fixture["files"]
    assert len(files)==5 and all(f["name"].startswith("RC30-"+fixture["tag"]+"-") for f in files)
    info=adb(serial,"shell","dumpsys","package",PKG)
    assert re.search(r"\bversionName=0\.12\.0-rc\.30\s*$",info,re.M)
    route=adb(serial,"shell","ip","-4","addr","show","wlan0")
    ip=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",route).group(1)
    profile=root/"receiver";profile.mkdir()
    card=request(profile,{"op":"fetch_identity","address":ip+":45843"})["card"]
    # Get exact fingerprint via inspect_card response.
    peer=request(profile,{"op":"inspect_card","card":card})
    expected_id=peer.get("id") or peer.get("fingerprint") or peer.get("peer")
    assert isinstance(expected_id,str) and re.fullmatch(r"[0-9a-f]{64}",expected_id), "No authenticated phone fingerprint"
    endpoint=Endpoint(profile)
    try:
        name="RC30 QA "+fixture["tag"]
        endpoint.call({"op":"presence_start","name":name,"port":45843})
        endpoint.call({"op":"granular_enable"})
        print("RECEIVER_READY",name,flush=True)
        deadline=time.monotonic()+180
        while time.monotonic()<deadline:
            offers=endpoint.call({"op":"granular_pending"})["offers"]
            matches=[o for o in offers if o["sender"]==expected_id and o["files"]==[{"name":f["name"],"size":f["size"]} for f in files]]
            if len(matches)==1:break
            # Picker selection order may differ: compare exact unordered set.
            matches=[o for o in offers if o["sender"]==expected_id and sorted((f["name"],f["size"]) for f in o["files"])==sorted((f["name"],f["size"]) for f in files)]
            if len(matches)==1:break
            time.sleep(.25)
        else:raise RuntimeError("Exact synthetic manifest not received")
        offer=matches[0]
        print("APPROVED_EXACT_MANIFEST",flush=True)
        result=endpoint.submit({"op":"granular_accept","session":offer["session"],"review":offer["review"]})
        done=result.result(timeout=120)
        assert done["completed"]==5 and done["failed_lanes"]==0
        for f in files:
            outputs=list((profile/"received").rglob(f["name"]))
            assert len(outputs)==1 and sha(outputs[0])==f["sha256"],f["name"]
        report={"scope":"physical Android RC30 app -> Windows RC29 native receiver, exact explicit synthetic manifest approval","result":done,"files":files,"sha256_matched":True}
        (root/"result.json").write_text(json.dumps(report,indent=2))
        print("PASS_REVERSE_RC30_5_OF_5_SHA256",root,flush=True)
        endpoint.call({"op":"granular_disable"})
    finally:endpoint.close()

if __name__=="__main__":
    p=argparse.ArgumentParser();p.add_argument("--serial",required=True);p.add_argument("--prepare",action="store_true");p.add_argument("--root",type=Path);a=p.parse_args()
    if a.prepare:prepare(a.serial)
    elif a.root:receive(a.serial,a.root.resolve())
    else:p.error("Specify --prepare or --root")
