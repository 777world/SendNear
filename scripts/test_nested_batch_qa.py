"""Isolated release-DLL folder manifest regression; no physical device or personal files."""
from test_beta_discovery import ROOT, request, sha
from pathlib import Path
import json, socket, subprocess, sys, tempfile, time

def main():
    with tempfile.TemporaryDirectory(prefix="nested-qa-", dir=ROOT/"verification") as tmp:
        base=Path(tmp); a=base/"sender"; b=base/"receiver"
        a.mkdir(); b.mkdir()
        own=request(a,{"op":"identity"}); peer=request(b,{"op":"identity"})
        request(a,{"op":"pair","card":peer["card"]})
        request(b,{"op":"pair","card":own["card"]})
        files=[]
        for i,(name,data) in enumerate([("Photos/2026/image.bin",b"sample"*50000),("Photos/empty.txt",b""),("Docs/report.txt",b"report")]):
            src=a/str(i); src.write_bytes(data)
            files.append({"path":str(src),"name":name})
        for names in [("../escape.txt","ok.txt"),("A/x.txt","a/y.txt"),("A","A/x.txt")]:
            bad=[dict(files[i],name=name) for i,name in enumerate(names)]
            try: request(a,{"op":"offer_prepare","card":peer["card"],"files":bad})
            except RuntimeError: pass
            else: raise AssertionError("Invalid names accepted: "+repr(names))
        print("PASS traversal, case-alias and file/directory conflict rejected before sending",flush=True)
        with socket.socket() as s:
            s.bind(("127.0.0.1",0)); addr="127.0.0.1:"+str(s.getsockname()[1])
        rx={"op":"receive","listen":True,"address":addr}
        worker=ROOT/"scripts/test_beta_discovery.py"
        proc=subprocess.Popen([sys.executable,str(worker),"--worker",str(b),json.dumps(rx)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        try:
            time.sleep(.7)
            sent=request(a,{"op":"send","listen":False,"address":addr,"files":files})
            out,err=proc.communicate(timeout=20)
            if proc.returncode: raise RuntimeError(err or out)
            received=json.loads(out)
            assert sent["count"]==received["count"]==len(files)
            for f in files: assert sha(Path(received["directory"])/f["name"])==sha(Path(f["path"]))
            print("PASS nested encrypted batch, empty file and folder structure; independent SHA-256 matches",flush=True)
        finally:
            if proc.poll() is None: proc.kill();proc.wait(timeout=5)
if __name__=="__main__":main()
