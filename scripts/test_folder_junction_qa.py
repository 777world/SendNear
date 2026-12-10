"""New folder protocol: source/destination junction confinement with synthetic roots."""
import _winapi
import os
import tempfile
from pathlib import Path
from test_beta_discovery import ROOT,request
from test_large_folder_qa import run_pair,reject

def main():
    with tempfile.TemporaryDirectory(prefix="folder-junction-qa-",dir=ROOT/"verification") as tmp:
        base=Path(tmp)
        a,b,source,target=(base/n for n in ("sender","receiver","source","target"))
        for p in (a,b,source,target):p.mkdir()
        sentinel=target/"sentinel.txt";sentinel.write_bytes(b"preserve outside target")
        (source/"one.txt").write_bytes(b"fixture")
        ai,bi=request(a,{"op":"identity"}),request(b,{"op":"identity"})
        request(a,{"op":"pair","card":bi["card"]});request(b,{"op":"pair","card":ai["card"]})
        link=source/"link"
        _winapi.CreateJunction(str(target),str(link))
        try:reject(a,{"op":"folder_plan","path":str(source)},"reparse points")
        finally:os.rmdir(link)
        plan=request(a,{"op":"folder_plan","path":str(source)})
        desc={k:plan[k] for k in ("folder_id","entries","bytes","hash")}
        send=dict(desc,op="folder_send",path=str(source));recv=dict(desc,op="folder_receive")
        link=b/"received-folders"
        _winapi.CreateJunction(str(target),str(link))
        try:
            tx,rx=run_pair(a,b,send,recv,timeout=20)
            assert not tx["ok"] and not rx["ok"],(tx,rx)
            assert "Unsafe receive directory" in rx["error"],rx
            assert list(target.iterdir())==[sentinel] and sentinel.read_bytes()==b"preserve outside target"
        finally:os.rmdir(link)
        print("PASS folder source and receive-root junctions rejected; external sentinel untouched",flush=True)

if __name__=="__main__":main()
