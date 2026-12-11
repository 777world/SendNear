"""Physical phone -> isolated Windows RC19 receiver, manual send selection.
Accept only the identified phone, exact synthetic fixture name and byte count.
"""
import argparse,json,os,re,subprocess,tempfile,time
from pathlib import Path
from test_beta_discovery import ROOT,request,sha
from test_parallel_transfer_qa import Receiver

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--serial",required=True)
    p.add_argument("--fixture",type=Path,required=True)
    p.add_argument("--mode",choices=["fast_transfer","secure_storage"],required=True)
    a=p.parse_args()
    assert not a.serial.startswith("emulator-") and ":" not in a.serial
    adb=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"
    cmd=[str(adb),"-s",a.serial]
    def shell(*args):return subprocess.check_output(cmd+["shell",*args],text=True,timeout=30)
    assert subprocess.check_output(cmd+["get-state"],text=True).strip()=="device"
    fixture=a.fixture.resolve(strict=True)
    assert fixture.stat().st_size==1073741824
    expected=sha(fixture)
    name="SN-RC19-OfficialReceiver-1457db5b.bin"
    assert shell("sha256sum","/sdcard/Download/SendNear/"+name).split()[0]==expected
    shell("am","start","-W","-n","com.sendnear.app/com.sendnear.preview.MainActivity")
    time.sleep(2)
    addr=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",shell("ip","-4","addr","show","wlan0")).group(1)
    with tempfile.TemporaryDirectory(prefix="reverse-rc19-",dir=ROOT/"verification") as tmp:
        root=Path(tmp)
        host=request(root,{"op":"local_addresses"})["addresses"][0]
        card=request(root,{"op":"fetch_identity","address":addr+":45843"})["card"]
        peer=Receiver(root,host)
        try:
            print("On SendNear phone, select "+name+" from Downloads/SendNear, send to Parallel QA receiver (Windows). Mode: "+a.mode,flush=True)
            deadline=time.monotonic()+95;offer=None
            while time.monotonic()<deadline:
                for o in peer.call({"op":"offer_inbox"})["offers"]:
                    if o.get("card")==card and o.get("count")==1 and o.get("bytes")==1073741824:
                        offer=o;break
                if offer:break
                time.sleep(.25)
            if not offer:raise RuntimeError("No approved test offer observed")
            start=time.perf_counter()
            received=peer.call({"op":"offer_accept","offer":offer,"quick":False,"receive_durability":a.mode})
            end=time.perf_counter()
            assert received["storage_verification"]==a.mode and received["files"]==[name]
            dest=Path(received["directory"])/name
            assert dest.resolve().is_relative_to(root.resolve()) and sha(dest)==expected
            row={"mode":a.mode,"scope":"official Android 0.11.1 sender to isolated RC19 Windows receiver; acceptance to native completion","bytes":1073741824,"seconds":end-start,"sha256_match":True}
            evidence=ROOT/"verification"/("reverse-rc19-"+a.mode+"-"+str(time.time_ns())+".json")
            evidence.write_text(json.dumps(row,indent=2),encoding="utf-8")
            print(json.dumps(row),flush=True)
        finally:peer.close()
if __name__=="__main__":main()
