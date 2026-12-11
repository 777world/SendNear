"""Physical USB-observed LAN benchmark, official Android receiver only.
Manual phone approval required. Uses only a synthetic fixture, no user files.
"""
import argparse, ctypes, json, os, re, subprocess, threading, time, uuid
from pathlib import Path
from test_beta_discovery import ROOT, request, sha

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--serial",required=True)
    p.add_argument("--fixture",type=Path,required=True)
    args=p.parse_args()
    assert not args.serial.startswith("emulator-") and ":" not in args.serial
    adb=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"
    cmd=[str(adb),"-s",args.serial]
    def shell(*a):return subprocess.check_output(cmd+["shell",*a],text=True,timeout=20)
    assert subprocess.check_output(cmd+["get-state"],text=True).strip()=="device"
    assert "versionName=0.11.1" in shell("dumpsys","package","com.sendnear.app")
    fixture=args.fixture.resolve(strict=True)
    assert fixture.stat().st_size==1073741824
    expected=sha(fixture)
    root=ROOT/"verification"/("official-phone-bench-"+uuid.uuid4().hex)
    root.mkdir()
    name="SN-RC19-OfficialReceiver-"+uuid.uuid4().hex[:8]+".bin"
    target="/sdcard/Download/SendNear/"+name
    assert shell("test","-e",target,";","echo","$?").strip()=="1"
    shell("am","start","-W","-n","com.sendnear.app/com.sendnear.preview.MainActivity")
    time.sleep(2)
    activity=shell("dumpsys","activity","activities")
    assert any("com.sendnear.app/" in line for line in activity.splitlines() if "topResumedActivity=" in line)
    route=shell("ip","-4","addr","show","wlan0")
    address=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",route).group(1)+":45843"
    request(root,{"op":"identity"})
    card=request(root,{"op":"fetch_identity","address":address})["card"]
    files=[{"path":str(fixture),"name":name}]
    t0=time.monotonic()
    prep=request(root,{"op":"offer_prepare","card":card,"files":files})
    t1=time.monotonic()
    print("Manual approval required on phone: "+name+"; code "+prep["code"],flush=True)
    result=request(root,{"op":"offer_send","card":card,"address":address,"name":"SendNear benchmark QA","session":prep["session"],"files":files,"direct":True})
    elapsed=time.monotonic()-t1
    assert result["count"]==1
    deadline=time.monotonic()+30
    while time.monotonic()<deadline:
        if shell("test","-f",target,";","echo","$?").strip()=="0":break
        time.sleep(.2)
    observed=time.monotonic()
    actual=shell("sha256sum",target).split()[0]
    assert actual.lower()==expected
    row={"scope":"RC19 Windows sender; official 0.11.1 Android receiver, NOT RC19 Fast mode","name":name,"bytes":1073741824,"prepare_s":t1-t0,"offer_to_native_complete_s":elapsed,"offer_to_observed_publication_s":observed-t1,"sha256_match":True}
    (root/"result.json").write_text(json.dumps(row,indent=2),encoding="utf-8")
    print(json.dumps(row),flush=True)
    print("Synthetic received file retained; no user data removed.",flush=True)
if __name__=="__main__":main()
