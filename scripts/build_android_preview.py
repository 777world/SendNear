"""Build a debug-only APK using the official installed Android SDK command-line tools."""
import os
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import zipfile
ROOT=Path(__file__).resolve().parent.parent
APP=ROOT/"apps/android-preview"
OUT=APP/"build"
SDK=Path(os.environ["LOCALAPPDATA"])/"Android/Sdk"
BT=SDK/"build-tools/36.0.0"
JAVA=Path(r"C:\Program Files\Android\Android Studio\jbr")
ENV=dict(os.environ,JAVA_HOME=str(JAVA),PATH=str(JAVA/"bin")+os.pathsep+os.environ["PATH"])
JAR=SDK/"platforms/android-36/android.jar"
def run(*args):
    subprocess.run([str(a) for a in args],check=True,env=ENV)
def main():
    OUT.mkdir(exist_ok=True)
    classes=OUT/"classes"
    if classes.exists(): shutil.rmtree(classes)
    classes.mkdir()
    dex=OUT/"dex"
    if dex.exists(): shutil.rmtree(dex)
    dex.mkdir()
    third_party=json.loads((ROOT/"apps/android-preview/third-party.json").read_text(encoding="utf-8"))
    qr=ROOT/third_party["zxing"]["path"]
    with qr.open("rb") as stream:
        if hashlib.file_digest(stream,"sha256").hexdigest()!=third_party["zxing"]["sha256"]:
            raise RuntimeError("QR library hash mismatch; refusing to package")
    run(JAVA/"bin/javac.exe","--release","8","-classpath",str(JAR)+os.pathsep+str(qr),"-d",classes,*sorted((APP/"src").rglob("*.java")))
    run(BT/"d8.bat","--min-api","26","--lib",JAR,"--output",dex,qr,*sorted(classes.rglob("*.class")))
    run(JAVA/"bin/java.exe","-version")
    run(os.sys.executable,ROOT/"scripts/prepare_brand_resources.py")
    base=OUT/"base.apk"
    resources=OUT/"resources.zip"
    run(BT/"aapt2.exe","compile","--dir",APP/"res","-o",resources)
    run(BT/"aapt2.exe","link","-I",JAR,"--manifest",APP/"AndroidManifest.xml","-o",base,resources)
    with zipfile.ZipFile(base,"a",compression=zipfile.ZIP_DEFLATED) as z:
        for f in dex.glob("classes*.dex"):z.write(f,f.name)
        for f in (APP/"assets").rglob("*"):
            if f.is_file():z.write(f,"assets/"+f.relative_to(APP/"assets").as_posix())
        z.write(ROOT/"tooling/winner-assets/ZXing-LICENSE.txt","assets/licenses/ZXing-LICENSE.txt")
        for abi, target in (("x86_64","x86_64-linux-android"),("arm64-v8a","aarch64-linux-android")):
            so=ROOT/"tooling/android-target"/target/"release/libsendnear_engine.so"
            if not so.is_file(): raise FileNotFoundError(so)
            z.write(so,"lib/"+abi+"/libsendnear_engine.so")
    aligned=OUT/"aligned.apk"
    run(BT/"zipalign.exe","-f","-P","16","4",base,aligned)
    key=ROOT/"tooling/sendnear-preview-debug.p12"
    if not key.exists():
        run(JAVA/"bin/keytool.exe","-genkeypair","-keystore",key,"-storetype","PKCS12","-storepass","android","-keypass","android","-alias","sendnear-preview","-keyalg","RSA","-keysize","2048","-validity","3650","-dname","CN=SendNear Internal Debug")
    apk=OUT/"SendNear-Internal.apk"
    run(BT/"apksigner.bat","sign","--ks",key,"--ks-key-alias","sendnear-preview","--ks-pass","pass:android","--key-pass","pass:android","--out",apk,aligned)
    run(BT/"apksigner.bat","verify","--verbose",apk)
    run(BT/"zipalign.exe","-c","-P","16","4",apk)
    run(BT/"aapt2.exe","dump","badging",apk)
    print("INTERNAL APK:",apk,flush=True)
if __name__=="__main__": main()
