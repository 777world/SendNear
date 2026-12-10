"""Send a harmless locally built QA APK to the explicitly attached phone."""
import json,uuid,os,re,subprocess,sys
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
def main():
    serial=sys.argv[1]
    assert not serial.startswith("emulator-") and ":" not in serial and "_adb-" not in serial
    adb=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"
    cmd=[str(adb),"-s",serial]
    assert subprocess.check_output(cmd+["get-state"],text=True).strip()=="device"
    activity=subprocess.check_output(cmd+["shell","dumpsys","activity","activities"],text=True)
    assert any("com.sendnear.uiqa/" in line for line in activity.splitlines() if "topResumedActivity=" in line)
    route=subprocess.check_output(cmd+["shell","ip","-4","addr","show","wlan0"],text=True)
    address=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",route).group(1)+":45843"
    root=ROOT/"verification"/("physical-apk-"+uuid.uuid4().hex);root.mkdir()
    fixture=ROOT/"tooling/SendNear-UIQA.apk"
    name="SendNear-QA-"+uuid.uuid4().hex[:8]+".apk"
    request(root,{"op":"identity"})
    card=request(root,{"op":"fetch_identity","address":address})["card"]
    files=[{"path":str(fixture),"name":name}]
    p=request(root,{"op":"offer_prepare","card":card,"files":files})
    state={"root":str(root),"name":name,"fixture":str(fixture),"hash":sha(fixture),"code":p["code"]}
    (ROOT/"tooling/physical-apk-current.json").write_text(json.dumps(state))
    print("Prepared physical-device APK test:",name,"code:",p["code"],flush=True)
    result=request(root,{"op":"offer_send","card":card,"address":address,"name":"SendNear UI QA","session":p["session"],"files":files,"direct":True})
    assert result["count"]==1
    target="/sdcard/Download/SendNear/"+name
    actual=subprocess.check_output(cmd+["shell","sha256sum",target],text=True).split()[0]
    assert actual.lower()==state["hash"].lower(),actual
    print("PASS real encrypted PC-to-phone APK transfer and independent physical-device SHA-256",flush=True)
if __name__=="__main__":main()
