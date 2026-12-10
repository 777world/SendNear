"""Isolated negative tests for the exact branding pin and derived notification."""
import shutil,subprocess,sys,tempfile
from pathlib import Path
from prepare_brand_resources import ROOT,verify_overlay
def main():
    pins=verify_overlay()
    with tempfile.TemporaryDirectory(prefix="sendnear-brand-guard-") as tmp:
        base=Path(tmp)
        names=list(pins)+["branding/approved-vector-sha256.json","apps/android-preview/res/drawable/ic_sendnear_notification.xml","scripts/prepare_brand_resources.py","apps/android-preview/res/drawable/ic_project_github.xml","apps/android-preview/assets/licenses/Octicons-LICENSE.txt"]
        for name in names:
            dest=base/name;dest.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(ROOT/name,dest)
        cmd=[sys.executable,str(base/"scripts/prepare_brand_resources.py")]
        def run():return subprocess.run(cmd,capture_output=True,text=True)
        assert run().returncode==0
        for name in ("branding/approved-vector-sha256.json","branding/approved-vector/icon-dark.svg","apps/windows-preview/Assets/SendNear.ico","apps/android-preview/res/drawable/sendnear_lockup_light.xml","apps/android-preview/res/drawable/ic_sendnear_notification.xml","apps/android-preview/res/drawable/ic_project_github.xml"):
            p=base/name;original=p.read_bytes()
            p.write_bytes(original+b"\n")
            result=run()
            assert result.returncode!=0,("Altered resource accepted",name)
            p.write_bytes(original)
            print("PASS rejected changed",name)
        assert run().returncode==0
    print("PASS fail-closed branding guards, without editing actual approved files")
if __name__=="__main__":main()
