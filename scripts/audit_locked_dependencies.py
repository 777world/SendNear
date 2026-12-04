"""Query public dependency versions against OSV; no app files, keys or credentials are uploaded.
Returns 0 only for a complete response with no known matching advisories, 1 on findings,
2 on incomplete scan. Not a substitute for review of bundled binaries or application code.
"""
import json,sys,tomllib,urllib.request
from pathlib import Path
from datetime import datetime,timezone
ROOT=Path(__file__).resolve().parents[1]
def inventory():
    packages=set()
    lock=tomllib.loads((ROOT/"experiments/transfer-bench/Cargo.lock").read_text(encoding="utf-8"))
    for p in lock["package"]:
        if p.get("source","").startswith("registry+https://github.com/rust-lang/crates.io-index"):
            packages.add(("crates.io",p["name"],p["version"]))
        elif "source" in p:raise RuntimeError("Unrecognized Cargo dependency source")
    lock=json.loads((ROOT/"apps/windows-preview/packages.lock.json").read_text(encoding="utf-8-sig"))
    for group in lock["dependencies"].values():
        for name,p in group.items():
            if p.get("type")=="Project":continue
            if not p.get("resolved"):raise RuntimeError("Unresolved NuGet package: "+name)
            packages.add(("NuGet",name,p["resolved"]))
    android=json.loads((ROOT/"apps/android-preview/third-party.json").read_text(encoding="utf-8"))
    for p in android.values():
        packages.add(("Maven",p["coordinate"],p["version"]))
    return sorted(packages)
def scan(packages):
    ids={p:set() for p in packages}
    pending=[(p,None) for p in packages]
    seen=set()
    while pending:
        batch,pending=pending[:100],pending[100:]
        queries=[]
        for p,token in batch:
            if (p,token) in seen:raise RuntimeError("Repeated OSV page token")
            seen.add((p,token))
            q={"package":{"ecosystem":p[0],"name":p[1]},"version":p[2]}
            if token:q["page_token"]=token
            queries.append(q)
        req=urllib.request.Request("https://api.osv.dev/v1/querybatch",data=json.dumps({"queries":queries}).encode(),headers={"Content-Type":"application/json","User-Agent":"SendNear-dependency-audit/1"},method="POST")
        with urllib.request.urlopen(req,timeout=25) as r:
            data=json.load(r)
        results=data.get("results")
        if not isinstance(results,list) or len(results)!=len(batch):raise RuntimeError("Incomplete OSV response")
        for (p,_),row in zip(batch,results):
            if not isinstance(row,dict) or any(k not in ("vulns","next_page_token") for k in row):raise RuntimeError("Unexpected OSV result")
            ids[p].update(v["id"] for v in row.get("vulns",[]))
            if row.get("next_page_token"):pending.append((p,row["next_page_token"]))
    return ids
def main():
    packages=inventory()
    print("Public registry dependencies:",len(packages),flush=True)
    out=ROOT/"tooling/dependency-audit.json"
    out.parent.mkdir(exist_ok=True)
    report={"checked_at":datetime.now(timezone.utc).isoformat(),"scope":"Cargo and NuGet locks plus pinned Android Maven library","packages":len(packages),"complete":False}
    try:
        findings=scan(packages)
        report["complete"]=True
        report["findings"]=[{"ecosystem":p[0],"name":p[1],"version":p[2],"advisories":sorted(v)} for p,v in findings.items() if v]
        print(json.dumps(report,indent=2))
        return 1 if report["findings"] else 0
    except Exception as e:
        report["error"]=str(e)
        print("INCOMPLETE:",e,file=sys.stderr)
        return 2
    finally:
        out.write_text(json.dumps(report,indent=2),encoding="utf-8")
if __name__=="__main__":sys.exit(main())
