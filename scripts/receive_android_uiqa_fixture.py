"""Receive a deliberately selected synthetic text fixture from physical QA phone."""
import os,re,sys,subprocess,time,socket,uuid,json
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver
def main():
    serial=sys.argv[1]
    fixture=None
    if len(sys.argv)==3 and sys.argv[2]=="--apk":
        prior=json.loads((ROOT/"tooling/physical-apk-current.json").read_text())
        fixture=Path(prior["fixture"]);name=prior["name"]
        assert sha(fixture)==prior["hash"]
    size=fixture.stat().st_size if fixture else len(b"SendNearUSBQA")
    assert not serial.startswith("emulator-") and ":" not in serial and "_adb-" not in serial
    adb=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"
    cmd=[str(adb),"-s",serial]
    assert subprocess.check_output(cmd+["get-state"],text=True).strip()=="device"
    route=subprocess.check_output(cmd+["shell","ip","-4","addr","show","wlan0"],text=True)
    phone=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",route).group(1)
    root=ROOT/"verification"/("physical-rx-"+uuid.uuid4().hex);root.mkdir()
    # Choose the local address of the actual route to the phone.
    with socket.socket(socket.AF_INET,socket.SOCK_DGRAM) as sock:
        sock.connect((phone,45843));host=sock.getsockname()[0]
    card=request(root,{"op":"fetch_identity","address":phone+":45843"})["card"]
    expected=request(root,{"op":"inspect_card","card":card})["id"]
    rx=Receiver(root,host)
    try:
        print("QA receiver",rx.address,"identity",rx.call({"op":"inspect_card","card":rx.card})["id"],flush=True)
        deadline=time.monotonic()+180
        while time.monotonic()<deadline:
            for offer in rx.call({"op":"offer_inbox"})["offers"]:
                if offer.get("sender")!=expected or offer.get("bytes")!=size:continue
                if offer.get("count")!=1:continue
                print("Verified expected physical phone offer",flush=True)
                data=rx.call({"op":"offer_accept","offer":offer})
                if fixture:
                    target=Path(data["directory"])/name
                    assert sha(target)==sha(fixture)
                    print("PASS physical Android history -> Windows; forwarded APK SHA-256 identical",flush=True)
                else:
                    files=list(Path(data["directory"]).rglob("*.txt"))
                    assert len(files)==1 and files[0].read_bytes()==b"SendNearUSBQA",data
                    print("PASS physical Android -> Windows; exact synthetic text payload verified",flush=True)
                return
            time.sleep(.15)
        raise RuntimeError("No matching QA offer")
    finally:rx.close()
if __name__=="__main__":main()
