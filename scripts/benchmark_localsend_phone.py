"""Physical LocalSend comparator, manual approval, synthetic 1 GiB fixture only."""
import argparse,json,os,re,subprocess,time,uuid
from pathlib import Path
from test_beta_discovery import ROOT,sha

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--serial",required=True)
    p.add_argument("--fixture",required=True,type=Path)
    p.add_argument("--cli",required=True,type=Path)
    a=p.parse_args()
    assert not a.serial.startswith("emulator-") and ":" not in a.serial
    cmd=[str(Path(os.environ["LOCALAPPDATA"])/"Android/Sdk/platform-tools/adb.exe"),"-s",a.serial]
    def shell(*args):return subprocess.check_output(cmd+["shell",*args],text=True,timeout=30)
    assert subprocess.check_output(cmd+["get-state"],text=True).strip()=="device"
    assert "versionName=1.19.0" in shell("dumpsys","package","org.localsend.localsend_app")
    cli=a.cli.resolve(strict=True)
    fixture=a.fixture.resolve(strict=True)
    assert fixture.stat().st_size==1073741824
    expected=sha(fixture)
    root=ROOT/"verification"/("localsend-phone-bench-"+uuid.uuid4().hex)
    root.mkdir()
    name="LS-RC19-Compare-"+uuid.uuid4().hex[:8]+".bin"
    source=root/name
    os.link(fixture,source)
    try:
        shell("am","start","-W","-n","org.localsend.localsend_app/.MainActivity")
        time.sleep(2)
        assert any("org.localsend.localsend_app/" in line for line in shell("dumpsys","activity","activities").splitlines() if "topResumedActivity=" in line)
        addr=re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/",shell("ip","-4","addr","show","wlan0")).group(1)
        env=dict(os.environ,XDG_CONFIG_HOME=str(root/"config"))
        print("Manual phone approval required for LocalSend benchmark QA: "+name,flush=True)
        t0=time.monotonic()
        with (root/"cli.log").open("wb") as log:
            result=subprocess.run([str(cli),"--alias","LocalSend benchmark QA","send","--to",addr,str(source)],env=env,stdout=log,stderr=subprocess.STDOUT,timeout=150)
        t1=time.monotonic()
        assert result.returncode==0,"LocalSend CLI failed; see cli.log"
        found=shell("find","/sdcard/Download","-maxdepth","3","-type","f","-name",name).splitlines()
        assert len(found)==1,"Expected exact unique received fixture"
        observed=time.monotonic()
        actual=shell("sha256sum",found[0]).split()[0]
        assert actual.lower()==expected,"SHA-256 mismatch"
        row={"scope":"LocalSend CLI 1.19.0 to physical LocalSend Android 1.19.0; includes discovery and manual approval","bytes":1073741824,"cli_to_complete_s":t1-t0,"cli_to_observed_publication_s":observed-t0,"sha256_match":True}
        (root/"result.json").write_text(json.dumps(row,indent=2),encoding="utf-8")
        print(json.dumps(row),flush=True)
    finally:source.unlink(missing_ok=True)
if __name__=="__main__":main()
