"""Physical RC31 public Android publication, synthetic local batch only."""
from __future__ import annotations
import argparse,json,os,re,time,uuid
from pathlib import Path
from benchmark_rc22_phone import adb,verify_device,PKG
from test_beta_discovery import ROOT,request,sha
from test_rc24_file_telemetry import Endpoint

def main():
    p=argparse.ArgumentParser();p.add_argument("--serial",required=True);a=p.parse_args()
    verify_device(a.serial)
    assert re.search(r"\bversionName=0\.12\.0-rc\.31\s*$",adb(a.serial,"shell","dumpsys","package",PKG),re.M)
    assert any(PKG+"/" in line for line in adb(a.serial,"shell","dumpsys","activity","activities").splitlines() if "topResumedActivity=" in line)
    ip=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",adb(a.serial,"shell","ip","-4","addr","show","wlan0")).group(1)
    addr=ip+":45843"
    tag=uuid.uuid4().hex[:8];root=ROOT/"verification"/("rc31-public-"+tag);root.mkdir()
    card=request(root,{"op":"fetch_identity","address":addr})["card"]
    files=[]
    for i,size in enumerate([2*1024*1024,1024*1024+3,0]):
        path=root/f"RC31-{tag}-{i+1}.bin";path.write_bytes(os.urandom(size));files.append({"name":path.name,"path":str(path)})
    ep=Endpoint(root)
    try:
        t=ep.submit({"op":"granular_send","card":card,"address":addr,"name":"RC31 Publication QA "+tag,"files":files})
        print("REVIEW_REQUIRED",tag,flush=True)
        done=t.result(timeout=100)
        assert done["completed"]==3 and done["failed_lanes"]==0 and done["verified_files"]==[]
        deadline=time.monotonic()+40;verified={}
        while time.monotonic()<deadline and len(verified)<3:
            for f in files:
                if f["name"] in verified:continue
                path="/sdcard/Download/SendNear/"+f["name"]
                try:output=adb(a.serial,"shell","sha256sum",path)
                except Exception:continue
                expected=sha(Path(f["path"]))
                if output.split() and output.split()[0].lower()==expected:verified[f["name"]]=expected
            if len(verified)<3:time.sleep(.5)
        assert len(verified)==3,verified
        (root/"result.json").write_text(json.dumps({"scope":"physical Windows native sender to RC31 Android; independent SHA-256 of public Downloads outputs","result":done,"files":verified},indent=2))
        print("PASS_RC31_PUBLIC_3_OF_3_SHA256",root,flush=True)
    finally:ep.close()
if __name__=="__main__":main()
