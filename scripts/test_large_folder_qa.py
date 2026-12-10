"""Large folder native TLS QA, with real process death and selective continuation."""
from __future__ import annotations
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
from test_beta_discovery import ROOT,request,sha
from test_checkpoint_qa import endpoint
from test_reconnect_qa import response

SCRIPT=Path(__file__).resolve()

def worker(root,cmd,interrupt):
    if interrupt:
        def monitor():
            until=time.monotonic()+120
            while time.monotonic()<until:
                try:
                    row=request(root,{"op":"transfer_active"})["transfer"]
                    if row and 24<=row["folder_entries_completed"]<row["folder_entries_total"]:
                        os._exit(77)
                except RuntimeError:pass
                time.sleep(.004)
        threading.Thread(target=monitor,daemon=True).start()
    try:result={"ok":True,"data":request(root,cmd)}
    except Exception as e:result={"ok":False,"error":str(e)}
    print(json.dumps(result),flush=True)

def spawn(root,cmd,interrupt=False):
    return subprocess.Popen([sys.executable,str(SCRIPT),"--worker",str(root),json.dumps(cmd),"1" if interrupt else "0"],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)

def run_pair(a,b,send,recv,interrupt=False,timeout=180):
    addr=endpoint()
    rx=spawn(b,dict(recv,address=addr),interrupt);tx=None
    try:
        time.sleep(.5);tx=spawn(a,dict(send,address=addr))
        if interrupt:
            out,err=rx.communicate(timeout=timeout)
            assert rx.returncode==77,(rx.returncode,out,err)
            assert not response(tx,timeout)["ok"]
            return None,None
        return response(tx,timeout),response(rx,timeout)
    finally:
        for p in (tx,rx):
            if p and p.poll() is None:p.kill();p.wait(timeout=5)

def reject(root,cmd,expected=None):
    try:request(root,cmd)
    except RuntimeError as e:
        if expected:assert expected.lower() in str(e).lower(),str(e)
    else:raise AssertionError("Invalid request accepted")

def snapshot(root):
    return {p.relative_to(root).as_posix():("dir",) if p.is_dir() else ("file",p.stat().st_size,sha(p)) for p in root.rglob("*")}

def main():
    started=time.monotonic()
    with tempfile.TemporaryDirectory(prefix="folder-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp);a,b,other,source=(base/n for n in ("sender","receiver","other","source"))
        for p in (a,b,other,source):p.mkdir()
        ai,bi=request(a,{"op":"identity"}),request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        request(other,{"op":"identity"});request(other,{"op":"pair","card":bi["card"]})
        # 2,048 files across 64 nested folders, plus empty files and directories.
        for i in range(64):
            d=source/"nested"/f"group-{i:03}"/"items";d.mkdir(parents=True)
            for j in range(32):
                (d/f"file-{j:03}.bin").write_bytes(f"{i}/{j}".encode() if j else b"")
        (source/"empty"/"deep"/"leaf").mkdir(parents=True)
        deep=source.joinpath(*[f"d{i:02}" for i in range(12)])
        deep.mkdir(parents=True);(deep/"last.txt").write_bytes(b"deep")
        plan=request(a,{"op":"folder_plan","path":str(source)})
        assert plan["files"]==2049 and plan["directories"]>=140,plan
        desc={k:plan[k] for k in ("folder_id","entries","bytes","hash")}
        send=dict(desc,op="folder_send",path=str(source));recv=dict(desc,op="folder_receive")
        tree=b/"received-folders"/desc["folder_id"]/"tree"
        expected=snapshot(source)
        assert len(expected)==plan["entries"]
        print(f"PASS planned {plan['files']} files, {plan['directories']} directories, {plan['entries']} entries",flush=True)
        # No destination before peer verifies the complete approved manifest.
        tx,rx=run_pair(a,b,send,dict(recv,hash="0"*64))
        assert not tx["ok"] and not rx["ok"] and "approved descriptor" in rx["error"],(tx,rx)
        assert not tree.exists()
        tx,rx=run_pair(other,b,send,recv)
        assert not tx["ok"] and not rx["ok"] and not tree.exists(),(tx,rx)
        # Source mutation fails before network connection.
        first=source/"nested"/"group-000"/"items"/"file-001.bin"
        original=first.read_bytes();first.write_bytes(b"modified")
        reject(a,dict(send,address=endpoint()),"approved descriptor")
        first.write_bytes(original)
        print("PASS descriptor mismatch, wrong peer and source mutation rejected",flush=True)
        run_pair(a,b,send,recv,interrupt=True)
        existing={k:v for k,v in snapshot(tree).items() if v[0]=="file"}
        assert 0<len(existing)<plan["files"],len(existing)
        preserved={k:(tree/k).stat().st_mtime_ns for k in existing}
        assert all(expected[k]==v for k,v in existing.items())
        print(f"PASS process killed after {len(existing)} verified file publications",flush=True)
        # A changed retained file must never be overwritten or skipped.
        name=next(k for k,v in existing.items() if v[1]>0)
        victim=tree/name;original=victim.read_bytes();victim.write_bytes(b"corrupted")
        tx,rx=run_pair(a,b,send,dict(recv,resume=True))
        assert not tx["ok"] and not rx["ok"],(tx,rx)
        assert victim.read_bytes()==b"corrupted"
        victim.write_bytes(original);os.utime(victim,ns=(victim.stat().st_atime_ns,preserved[name]))
        print("PASS corrupt retained file refused without overwrite",flush=True)
        tx,rx=run_pair(a,b,send,dict(recv,resume=True))
        assert tx["ok"] and rx["ok"],(tx,rx)
        sd,rd=tx["data"],rx["data"]
        assert sd["skipped_files"]==rd["skipped_files"]==len(existing),(sd,rd,len(existing))
        assert snapshot(tree)==expected
        assert all((tree/k).stat().st_mtime_ns==v for k,v in preserved.items())
        assert sd["transmitted_bytes"]==rd["transmitted_bytes"]==plan["bytes"]-sum(v[1] for v in existing.values())
        print(f"PASS {plan['files']} files verified; skipped {len(existing)} preserved files; exact paths, empty directories, hashes and timestamps; {time.monotonic()-started:.1f}s total QA",flush=True)
        tx,rx=run_pair(a,b,send,recv)
        assert not tx["ok"] and not rx["ok"] and snapshot(tree)==expected
        print("PASS existing tree cannot be overwritten by a fresh dispatch",flush=True)

if __name__=="__main__":
    if len(sys.argv)==5 and sys.argv[1]=="--worker":worker(Path(sys.argv[2]),json.loads(sys.argv[3]),sys.argv[4]=="1")
    else:main()
