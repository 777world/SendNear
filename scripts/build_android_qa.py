"""Build isolated instrumentation APK, never included in consumer APK."""
from build_android_preview import ROOT, BT, JAVA,JAR,run
from pathlib import Path
import shutil,zipfile
APP=ROOT/"apps/android-qa";OUT=APP/"build";OUT.mkdir(exist_ok=True)
classes=OUT/"classes";dex=OUT/"dex"
for p in (classes,dex):
    if p.exists():shutil.rmtree(p)
    p.mkdir()
target=ROOT/"apps/android-preview/build/classes"
run(JAVA/"bin/javac.exe","--release","8","-classpath",str(JAR)+";"+str(target),"-d",classes,*APP.joinpath("src").rglob("*.java"))
run(BT/"d8.bat","--min-api","29","--lib",JAR,"--classpath",target,"--output",dex,*classes.rglob("*.class"))
base=OUT/"base.apk";aligned=OUT/"aligned.apk";apk=OUT/"SendNear-QA.apk"
run(BT/"aapt2.exe","link","-I",JAR,"--manifest",APP/"AndroidManifest.xml","-o",base)
with zipfile.ZipFile(base,"a",compression=zipfile.ZIP_DEFLATED) as z:z.write(dex/"classes.dex","classes.dex")
run(BT/"zipalign.exe","-f","4",base,aligned)
run(BT/"apksigner.bat","sign","--ks",ROOT/"tooling/sendnear-preview-debug.p12","--ks-key-alias","sendnear-preview","--ks-pass","pass:android","--key-pass","pass:android","--out",apk,aligned)
run(BT/"apksigner.bat","verify",apk)
print("QA APK built",flush=True)
