"""Build a self-contained per-user SendNear installer from an explicit release payload."""
import argparse,hashlib,json,os,re,subprocess
from pathlib import Path
from prepare_brand_resources import verify_overlay
ROOT=Path(__file__).resolve().parents[1]
PAYLOAD=ROOT/"dist/SendNear-release-candidate-win-x64"
ALLOWED={".dll",".exe",".xbf",".winmd",".pri",".json",".mui",".svg",".ico",".txt",".ttf",".wav",".html",".png"}
def sha(p):
    with p.open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--makensis",required=True,type=Path)
    p.add_argument("--qa",action="store_true")
    p.add_argument("--payload",type=Path,default=PAYLOAD)
    p.add_argument("--output",type=Path,help="New installer filename directly under dist")
    p.add_argument("--work-name",default="installer-slate-goodbye",help="Separate generated inventory folder under tooling")
    p.add_argument("--vcvars",type=Path,help="x86 Visual C++ environment script; auto-detected when omitted")
    a=p.parse_args()
    payload=a.payload.resolve(strict=True)
    dist=(ROOT/"dist").resolve(strict=True)
    if payload.parent!=dist or not payload.is_dir():raise ValueError("Select a direct dist payload directory")
    if not re.fullmatch(r"installer-[a-z0-9-]+",a.work_name):raise ValueError("Invalid work directory name")
    compiler=a.makensis.resolve(strict=True)
    assert subprocess.check_output([str(compiler),"/VERSION"],text=True).strip()=="v3.13"
    output=ROOT/"dist"/("SendNear-Setup-0.4.1-slate-goodbye-qa.exe" if a.qa else "SendNear-Setup-0.4.1-slate-goodbye-rc.exe")
    if a.output is not None:output=a.output.resolve()
    if output.parent!=dist or output.suffix.lower()!=".exe" or not re.fullmatch(r"SendNear-Setup-[A-Za-z0-9.-]+\.exe",output.name):raise ValueError("Invalid output path")
    if output.exists():raise FileExistsError("Keep previous installer; select a new output name")
    generated=ROOT/"tooling"/a.work_name;generated.mkdir(parents=True,exist_ok=True)
    style=generated/("style-qa" if a.qa else "style-release");style.mkdir(exist_ok=True)
    vcvars=a.vcvars
    if vcvars is None:
        vswhere=Path(os.environ["ProgramFiles(x86)"])/"Microsoft Visual Studio/Installer/vswhere.exe"
        installation=subprocess.check_output([str(vswhere),"-latest","-products","*","-requires","Microsoft.VisualStudio.Component.VC.Tools.x86.x64","-property","installationPath"],text=True).strip()
        if not installation:raise RuntimeError("Visual C++ x86 build tools required")
        vcvars=Path(installation)/"VC/Auxiliary/Build/vcvars32.bat"
    vcvars=vcvars.resolve(strict=True)
    pinned=verify_overlay()
    assert payload.is_dir() and not a.payload.is_symlink()
    for path,digest in pinned.items():
        prefix="apps/windows-preview/"
        if path.startswith(prefix) and sha(payload/path[len(prefix):])!=digest:
            raise RuntimeError("Stale installer branding: "+path)
    files=[];dirs=set()
    for item in sorted(payload.rglob("*")):
        rel=item.relative_to(payload).as_posix()
        if not re.fullmatch(r"[A-Za-z0-9_. /-]+",rel) or any(x.startswith(".") for x in rel.split("/")):raise ValueError("Unexpected payload path: "+rel)
        if item.is_symlink() or getattr(item.lstat(),"st_file_attributes",0)&0x400:raise ValueError("Linked payload path")
        if item.is_dir():dirs.add(rel);continue
        if item.suffix.lower() not in ALLOWED or re.search(r"(?i)(screenshot|window-check|icon-check|credential|private.key|qa[-_])",rel):raise ValueError("Unexpected payload file: "+rel)
        if item.suffix.lower()==".exe" and rel not in {"SendNear.exe","RestartAgent.exe","createdump.exe"}:raise ValueError("Unexpected executable: "+rel)
        files.append((rel,item.stat().st_size,sha(item)))
    names={r for r,_,_ in files}
    assert {"SendNear.exe","SendNear.dll","sendnear_engine.dll","App.xbf","MainWindow.xbf","SendNear.pri","Assets/SendNear.ico"}<=names
    assert sha(payload/"sendnear_engine.dll")==sha(ROOT/"experiments/transfer-bench/target/release/sendnear_engine.dll"),"Stale engine payload"
    # Explicit source compilation on each build; never reuse a stale style binary.
    source=ROOT/"scripts/installer/SendNearStyle.cpp"
    command=f'call "{vcvars}" && cl /nologo /LD /O2 /MT /W4 /WX /EHsc /std:c++17 /D_WIN32_WINNT=0x0A00 "{source}" /Fo:"{style/"SendNearStyle.obj"}" /link /OUT:"{style/"SendNearStyle.dll"}" /IMPLIB:"{style/"SendNearStyle.lib"}" user32.lib gdi32.lib'
    batch=style/"compile.cmd"
    batch.write_text("@echo off\n"+command+"\nexit /b %errorlevel%\n",encoding="utf-8")
    subprocess.run(["cmd.exe","/d","/c",str(batch)],check=True,cwd=ROOT)

    def win(s):return s.replace("/","\\")
    inv=generated/("inventory-qa.nsh" if a.qa else "inventory.nsh")
    lines=[f'!define ESTIMATED_KIB {sum(n for _,n,_ in files)//1024+1}',"!macro CheckInventory PREFIX"]
    for path in sorted(dirs)+[x[0] for x in files]:
        lines += [f'  Push "$INSTDIR\\{win(path)}"', '  Call ${PREFIX}CheckPath']
    lines+=["!macroend","!macro InstallInventory"]
    current=None
    total=sum(n for _,n,_ in files); done=0; last=-1
    for path,size,_ in files:
        parent=str(Path(path).parent)
        if parent!=current:
            current=parent
            lines.append('  SetOutPath "$INSTDIR'+("" if parent=="." else "\\"+win(parent))+'"')
        lines += [f'  File "${{PAYLOAD}}\\{win(path)}"']
        done+=size
        progress=min(99,done*99//total)
        lines.append("  IfErrors failed")
        if progress!=last:
            lines.append(f"  SendMessage $HWNDPARENT 0x8029 {progress} 0")
            last=progress
    lines+=["!macroend","!macro RemoveInventory"]
    done=0; last=-1
    for path,size,_ in files:
        lines.append(f'  Delete "$INSTDIR\\{win(path)}"')
        lines.append("  IfErrors removeFailed")
        done+=size
        progress=min(99,done*99//total)
        if progress!=last:
            lines.append(f"  SendMessage $HWNDPARENT 0x8029 {progress} 0")
            last=progress
    lines+=["!macroend","!macro RemoveDirectories"]
    lines += [f'  RMDir "$INSTDIR\\{win(path)}"' for path in sorted(dirs,key=lambda x:(-x.count("/"),x))]
    lines+=["!macroend"]
    inv.write_text("\n".join(lines)+"\n",encoding="utf-8")
    (generated/"payload.json").write_text(json.dumps([{"path":r,"size":n,"sha256":h} for r,n,h in files],indent=2),encoding="utf-8")
    args=[str(compiler),"/V2","/WX",f"/DPAYLOAD={payload}",f"/DOUTPUT={output}",f"/DINVENTORY={inv}",f"/DSTYLEDIR={style}"]
    if a.qa:args.append("/DQA")
    subprocess.run(args+[str(ROOT/"scripts/installer/SendNear.nsi")],check=True,cwd=ROOT)
    assert output.stat().st_size>1000000
    print("Installer:",output.name,"Bytes:",output.stat().st_size,"SHA-256:",sha(output),flush=True)
if __name__=="__main__":main()
