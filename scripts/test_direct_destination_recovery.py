"""Process-death destination recovery on a dedicated, idle emulator only."""
import os,subprocess,uuid,zipfile
from build_android_preview import ROOT,APP,OUT,SDK,BT,JAVA,JAR,run
ADB=SDK/"platform-tools/adb.exe"
def main():
    serial=os.environ.get("SENDNEAR_QA_AVD","emulator-5560")
    if not serial.startswith("emulator-"):raise RuntimeError("Emulator required")
    def adb(*args,check=True):
        return subprocess.run([str(ADB),"-s",serial,*args],capture_output=True,text=True,check=check,timeout=60)
    assert adb("emu","avd","name").stdout.splitlines()[0]=="SendNear_API33"
    assert adb("shell","getprop","sys.boot_completed").stdout.strip()=="1"
    assert "ServiceRecord" not in adb("shell","dumpsys","activity","services","com.sendnear.preview").stdout
    folder=OUT/"destination-recovery-qa";folder.mkdir(exist_ok=True)
    classes=folder/"classes";classes.mkdir(exist_ok=True)
    dex=folder/"dex";dex.mkdir(exist_ok=True)
    manifest=folder/"AndroidManifest.xml"
    manifest.write_text('<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.sendnear.preview.qa"><uses-sdk android:minSdkVersion="26" android:targetSdkVersion="33"/><application android:debuggable="true"/><instrumentation android:name="com.sendnear.preview.DestinationRecoveryTest" android:targetPackage="com.sendnear.preview"/></manifest>',encoding="utf-8")
    run(JAVA/"bin/javac.exe","--release","8","-classpath",str(JAR)+os.pathsep+str(OUT/"classes"),"-d",classes,APP/"tests/instrumented/DestinationRecoveryTest.java")
    run(BT/"d8.bat","--min-api","26","--lib",JAR,"--classpath",OUT/"classes","--output",dex,*sorted(classes.rglob("*.class")))
    base=folder/"base.apk";aligned=folder/"aligned.apk";apk=folder/"qa.apk"
    run(BT/"aapt2.exe","link","-I",JAR,"--manifest",manifest,"-o",base)
    with zipfile.ZipFile(base,"a",compression=zipfile.ZIP_DEFLATED) as z:z.write(dex/"classes.dex","classes.dex")
    run(BT/"zipalign.exe","-f","4",base,aligned)
    run(BT/"apksigner.bat","sign","--ks",ROOT/"tooling/sendnear-preview-debug.p12","--ks-key-alias","sendnear-preview","--ks-pass","pass:android","--key-pass","pass:android","--out",apk,aligned)
    print(adb("install","--no-incremental","-r",str(apk)).stdout)
    token=uuid.uuid4().hex
    def phase(p):return adb("shell","am","instrument","-w","-e","phase",p,"-e","token",token,"com.sendnear.preview.qa/com.sendnear.preview.DestinationRecoveryTest",check=False)
    prior=os.environ.get("SENDNEAR_QA_PRIOR_FIXTURE","")
    if prior:
        cleanup=adb("shell","am","instrument","-w","-e","phase","cleanup","-e","token",token,"-e","prior",prior,"com.sendnear.preview.qa/com.sendnear.preview.DestinationRecoveryTest",check=False)
        print(cleanup.stdout,cleanup.stderr,flush=True)
        assert "PASS prior interrupted synthetic allocation:" in cleanup.stdout
    first=phase("interrupt");print(first.stdout,first.stderr,flush=True)
    second=phase("recover");print(second.stdout,second.stderr,flush=True)
    assert "PASS process death, hidden complete/short rows, same-URI recovery, exact bytes, idempotent retry" in second.stdout
    print("PASS actual Android MediaStore recovery across process death",flush=True)
if __name__=="__main__":main()
