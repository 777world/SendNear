"""Physical USB-only Android SendNear UI and APK-history regression.
Uses only an explicitly selected QA package, synthetic file and local sender.
Never toggles install permission or confirms installation.
"""
from __future__ import annotations
import argparse,io,os,re,subprocess,sys,tempfile,threading,time,uuid,xml.etree.ElementTree as ET
from pathlib import Path
from PIL import Image
from test_beta_discovery import ROOT,request,sha

PKG="com.sendnear.uiqa"
ADB=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--serial",required=True)
    args=parser.parse_args()
    if args.serial.startswith("emulator-") or ":" in args.serial or "_adb-" in args.serial:raise RuntimeError("Physical USB serial required")
    devices=subprocess.check_output([str(ADB),"devices","-l"],text=True)
    line=next((x for x in devices.splitlines() if x.startswith(args.serial+" ")),None)
    if not line or " device " not in line or "model:" not in line:raise RuntimeError("Physical USB device unavailable")
    def adb(*args,timeout=20,binary=False):
        return subprocess.check_output([str(ADB),"-s",parser_args.serial,*args],timeout=timeout,text=not binary)
    parser_args=args
    assert adb("get-state").strip()=="device"
    assert f"package:{PKG}" in adb("shell","pm","list","packages",PKG)
    def top():
        lines=adb("shell","dumpsys","activity","activities").splitlines()
        return next((s.strip() for s in lines if "topResumedActivity=" in s or "mResumedActivity:" in s),"")
    def nodes(qa=True):
        # Never reuse a stale hierarchy if the device's UIAutomator cannot
        # find an idle state (observed on the actual MIUI device).
        path="/sdcard/sendnear-uiqa-"+uuid.uuid4().hex+".xml"
        try:
            outcome=adb("shell","uiautomator","dump",path,timeout=25)
            if "dumped to:" not in outcome.lower():
                raise RuntimeError("UIAutomator did not return a fresh hierarchy; use app-only screenshot-assisted QA")
            raw=adb("exec-out","cat",path,binary=True)
        finally:
            adb("shell","rm","-f",path)
        allnodes=list(ET.fromstring(raw).iter("node"))
        return [n for n in allnodes if not qa or n.get("package")==PKG]
    def find(name,rows=None,clickable=None):
        for node in rows if rows is not None else nodes():
            if name not in (node.get("text"),node.get("content-desc")):continue
            if clickable is not None and (node.get("clickable")=="true")!=clickable:continue
            bounds=tuple(map(int,re.findall(r"\d+",node.get("bounds",""))))
            if len(bounds)==4 and bounds[2]>bounds[0] and bounds[3]>bounds[1]:return node,bounds
        return None
    def wait(name,clickable=None,timeout=25):
        end=time.monotonic()+timeout
        while time.monotonic()<end:
            rows=nodes()
            hit=find(name,rows,clickable)
            if hit:return hit
            time.sleep(.2)
        raise RuntimeError("QA screen missing expected element: "+name)
    def tap(name,clickable=None):
        _,(x,y,r,b)=wait(name,clickable)
        adb("shell","input","tap",str((x+r)//2),str((y+b)//2))
        time.sleep(.35)
    def shot(name):
        if PKG not in top():raise RuntimeError("QA app not foreground; won't capture other app")
        data=adb("exec-out","screencap","-p",binary=True)
        (out/(name+".png")).write_bytes(data)
        return Image.open(io.BytesIO(data)).convert("RGB")
    out=ROOT/"verification"/("phone-uiqa-"+uuid.uuid4().hex);out.mkdir()
    print("Physical phone QA evidence:",out,flush=True)
    if PKG not in top():raise RuntimeError("Open the isolated SendNear QA app first")
    tap("Send",True)
    rows=nodes()
    labels=("Files","Media","Paste","Text","Folder","Apps")
    hits=[find(name,rows,True) for name in labels]
    assert all(hits),"Missing source choices"
    image=shot("send-neutral")
    colors=[]
    for _,(x,y,r,b) in hits:
        # Sample background inside top edge, away from icon/text and ripple corners.
        colors.append(image.getpixel((x+(r-x)//5,y+(b-y)//5)))
    assert len(set(colors))==1,colors
    print("PASS six equal idle tile backgrounds on physical screen",colors[0],flush=True)
    tap("Files",True)
    end=time.monotonic()+12
    while PKG in top() and time.monotonic()<end:time.sleep(.2)
    assert PKG not in top(),"File picker did not open"
    print("PASS intentional Files tap opens Android picker",flush=True)
    adb("shell","input","keyevent","4");time.sleep(.6)
    assert PKG in top()
    tap("Activity",True);tap("Transfers",True)
    wait("No transfer attempts yet")
    shot("transfer-history-empty")
    tap("Received",True);tap("Receive",True)
    wait("Ready to receive")
    # PC→actual phone; USB is used for UI automation, Wi-Fi for SendNear data.
    route=adb("shell","ip","-4","addr","show","wlan0")
    phone=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",route).group(1)
    address=phone+":45843"
    root=out/"pc-sender";root.mkdir()
    request(root,{"op":"identity"})
    card=request(root,{"op":"fetch_identity","address":address})["card"]
    fixture=ROOT/"tooling/SendNear-UIQA.apk"
    name="SendNear-QA-"+uuid.uuid4().hex[:8]+".apk"
    files=[{"path":str(fixture),"name":name}]
    prepared=request(root,{"op":"offer_prepare","card":card,"files":files})
    result=[];errors=[]
    def send():
        try:result.append(request(root,{"op":"offer_send","card":card,"address":address,"name":"SendNear UI QA","session":prepared["session"],"files":files,"direct":True}))
        except Exception as exc:errors.append(str(exc))
    thread=threading.Thread(target=send,daemon=True);thread.start()
    try:
        wait("Receive from SendNear UI QA?",timeout=25)
        wait("Security code: "+prepared["code"])
        shot("incoming-apk")
        tap("Accept",True)
        thread.join(40)
        assert not thread.is_alive() and not errors and result[0]["count"]==1,(errors,result)
        # Direct published file is independently hashed on the phone.
        target="/sdcard/Download/SendNear/"+name
        checksum=adb("shell","sha256sum",target).split()[0]
        assert checksum.lower()==sha(fixture).lower(),checksum
        print("PASS real PC-to-phone signed APK transfer; independent SHA-256 matches",flush=True)
    finally:
        if thread.is_alive():
            row=request(root,{"op":"transfer_active"})["transfer"]
            if row:request(root,{"op":"transfer_cancel","id":row["id"]})
            thread.join(10)
    tap("Activity",True)
    # History may still be refreshing after direct publication.
    wait("Install APK: "+name,True)
    shot("received-apk")
    tap("Install APK: "+name,True)
    rows=nodes()
    allowed=find("Install APK?",rows) is not None
    if allowed:
        wait("Continue",True)
        shot("apk-confirmation")
        # Do not install. The confirmation sheet is sufficient to check the
        # explicit action. System install requires separate user consent.
        tap("Cancel",True)
        print("PASS received APK opens explicit installation confirmation; no installation",flush=True)
    else:
        wait("Allow APK installation?")
        shot("apk-permission")
        tap("Open Android settings",True)
        end=time.monotonic()+10
        while PKG in top() and time.monotonic()<end:time.sleep(.2)
        assert PKG not in top(),"Android install-source settings did not open"
        # Do not toggle unknown-source authorization.
        adb("shell","input","keyevent","4");time.sleep(.7)
        assert PKG in top()
        print("PASS received APK opens explicit permission flow and native Android settings; security unchanged",flush=True)
    tap("Transfers",True)
    wait("Receive · Completed")
    shot("transfer-history-completed")
    print("PASS Android native transfer history shows completed receive",flush=True)
    print("QA received fixture:",name,flush=True)

if __name__=="__main__":main()
