"""Build an internal APK or a non-debuggable unsigned release candidate."""
import os
import argparse
import re
import xml.etree.ElementTree as ET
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
    global OUT
    parser=argparse.ArgumentParser()
    parser.add_argument("--unsigned-release",action="store_true",help="Separate non-debuggable candidate; never use the internal debug key")
    parser.add_argument("--candidate-directory",default="release-candidate",help="Separate build subdirectory for unsigned candidates")
    parser.add_argument("--application-id")
    parser.add_argument("--version-name")
    parser.add_argument("--version-code",type=int)
    parser.add_argument("--target-sdk",type=int)
    args=parser.parse_args()
    if not re.fullmatch(r"release-candidate(?:-[a-z0-9]+)*",args.candidate_directory) or (not args.unsigned_release and args.candidate_directory!="release-candidate"):
        parser.error("Invalid candidate directory")
    identity=(args.application_id,args.version_name,args.version_code,args.target_sdk)
    if any(x is not None for x in identity):
        if not args.unsigned_release or any(x is None for x in identity):
            parser.error("Release identity requires --unsigned-release and all four identity options")
        if (not re.fullmatch(r"[a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*){2,}",args.application_id)
            or args.application_id.endswith(".preview")
            or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[0-9]+)?",args.version_name)
            or not 1<=args.version_code<=2100000000 or not 33<=args.target_sdk<=36):
            parser.error("Invalid release identity/version/target SDK")
    OUT.mkdir(exist_ok=True)
    manifest=APP/"AndroidManifest.xml"
    if args.unsigned_release:
        OUT=OUT/args.candidate_directory
        OUT.mkdir(exist_ok=True)
        tree=ET.parse(manifest)
        ns="http://schemas.android.com/apk/res/android"
        ET.register_namespace("android",ns)
        tree.getroot().find("application").set("{"+ns+"}debuggable","false")
        version="{"+ns+"}versionName"
        tree.getroot().set(version,tree.getroot().get(version,"0").removesuffix("-internal")+"-rc")
        if args.application_id:
            # Keep Java/JNI namespace stable while assigning a separate app ID.
            manifest_root=tree.getroot()
            java_namespace=manifest_root.get("package")
            for component in manifest_root.find("application"):
                name=component.get("{"+ns+"}name","")
                if name.startswith("."):
                    component.set("{"+ns+"}name",java_namespace+name)
            manifest_root.set("package",args.application_id)
            manifest_root.set(version,args.version_name)
            manifest_root.set("{"+ns+"}versionCode",str(args.version_code))
            manifest_root.find("uses-sdk").set("{"+ns+"}targetSdkVersion",str(args.target_sdk))
        manifest=OUT/"AndroidManifest.xml"
        tree.write(manifest,encoding="utf-8",xml_declaration=True)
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
    # Avoid Windows batch command-line limits when generated class counts grow.
    compiled=OUT/"compiled-classes.jar"
    with zipfile.ZipFile(compiled,"w",compression=zipfile.ZIP_DEFLATED) as archive:
        for f in sorted(classes.rglob("*.class")):
            archive.write(f,f.relative_to(classes).as_posix())
    run(BT/"d8.bat","--min-api","26","--lib",JAR,"--output",dex,qr,compiled)
    run(JAVA/"bin/java.exe","-version")
    run(os.sys.executable,ROOT/"scripts/prepare_brand_resources.py")
    base=OUT/"base.apk"
    resources=OUT/"resources.zip"
    run(BT/"aapt2.exe","compile","--dir",APP/"res","-o",resources)
    run(BT/"aapt2.exe","link","-I",JAR,"--manifest",manifest,"-o",base,resources)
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
    if args.unsigned_release:
        candidate=OUT/"SendNear-ReleaseCandidate-unsigned.apk"
        shutil.copyfile(aligned,candidate)
        run(BT/"zipalign.exe","-c","-P","16","4",candidate)
        badging=subprocess.check_output([str(BT/"aapt2.exe"),"dump","badging",str(candidate)],text=True,env=ENV)
        if "application-debuggable" in badging:raise RuntimeError("Release candidate is debuggable")
        if args.application_id:
            expected=f"package: name='{args.application_id}' versionCode='{args.version_code}' versionName='{args.version_name}'"
            if expected not in badging or f"targetSdkVersion:'{args.target_sdk}'" not in badging:
                raise RuntimeError("Release candidate identity mismatch")
        print("UNSIGNED RELEASE CANDIDATE:",candidate,flush=True)
        return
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
