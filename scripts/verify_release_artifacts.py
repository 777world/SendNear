"""Fail-closed release artifact verification. No private keys or passwords.
Run against final, externally signed artifacts. Internal debug artifacts are rejected."""
import argparse,hashlib,json,os,re,subprocess,sys,zipfile
from pathlib import Path

def require(condition,message):
    if not condition:raise ValueError(message)
def run(*args):
    r=subprocess.run([str(a) for a in args],capture_output=True,text=True,errors="replace",timeout=120)
    require(r.returncode==0,Path(args[0]).name+" verification failed")
    return r.stdout+r.stderr
def pin(value):
    normalized=value.replace(":","").lower()
    require(re.fullmatch(r"[0-9a-f]{64}",normalized),"Expected SHA-256 certificate fingerprint")
    return normalized
def digest(path):
    with path.open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
def check_android(badging,certificate_output,expected_package,expected_signer,min_target):
    require("application-debuggable" not in badging,"Debuggable Android APK")
    match=re.search(r"^package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'",badging,re.M)
    require(match and match.group(1)==expected_package,"Unexpected Android application ID")
    require(not expected_package.endswith(".preview") and not re.search(r"(?i)internal|debug|preview",match.group(3)),"Internal Android identity/version")
    require(int(match.group(2))>0,"Invalid version code")
    target=re.search(r"^targetSdkVersion:'(\d+)'",badging,re.M)
    require(target and int(target.group(1))>=min_target,"Android target SDK below selected release policy")
    require("Verified using v2 scheme (APK Signature Scheme v2): true" in certificate_output,"APK v2 verification missing")
    require("Verified using v3 scheme (APK Signature Scheme v3): true" in certificate_output,"APK v3 verification missing")
    signer=re.findall(r"Signer #\d+ certificate SHA-256 digest:\s*([0-9a-fA-F:]+)",certificate_output)
    require(len(signer)==1 and pin(signer[0])==pin(expected_signer),"Unexpected APK signing certificate")
    require(not re.search(r"(?i)certificate DN:.*(?:android debug|internal debug)",certificate_output),"Debug signing certificate")
    return {"package":match.group(1),"version_code":int(match.group(2)),"version":match.group(3),"target_sdk":int(target.group(1))}
def check_windows_status(info,expected_signer):
    require(info.get("status")=="Valid","Windows Authenticode signature not valid")
    require(info.get("timestamp") is True,"Windows timestamp missing")
    require(pin(info.get("signer_sha256",""))==pin(expected_signer),"Unexpected Windows signing certificate")
def windows_status(path):
    # Pass artifact path through an environment variable, never as source code.
    env=dict(os.environ,SENDNEAR_VERIFY_FILE=str(path.resolve()))
    script="""$s=Get-AuthenticodeSignature -LiteralPath $env:SENDNEAR_VERIFY_FILE
$hash=''
if($s.SignerCertificate){$hash=[System.BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash($s.SignerCertificate.RawData)).Replace('-','').ToLowerInvariant()}
@{status=$s.Status.ToString();signer_sha256=$hash;timestamp=($null -ne $s.TimeStamperCertificate)} | ConvertTo-Json -Compress"""
    r=subprocess.run(["powershell.exe","-NoProfile","-NonInteractive","-Command",script],env=env,capture_output=True,text=True,timeout=60,check=True)
    return json.loads(r.stdout)
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--apk",type=Path,required=True)
    p.add_argument("--windows-app",type=Path,required=True)
    p.add_argument("--windows-engine",type=Path,required=True)
    p.add_argument("--installer",type=Path,required=True)
    p.add_argument("--android-build-tools",type=Path,required=True)
    p.add_argument("--signtool",type=Path,required=True)
    p.add_argument("--java-home",type=Path,required=True)
    p.add_argument("--android-package",required=True)
    p.add_argument("--android-signer",required=True,help="public certificate SHA-256")
    p.add_argument("--windows-signer",required=True,help="public certificate SHA-256")
    p.add_argument("--min-target-sdk",type=int,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    paths=[a.apk,a.windows_app,a.windows_engine,a.installer]
    require(len({f.resolve() for f in paths})==4 and all(f.is_file() and not f.is_symlink() for f in paths),"Distinct regular artifact files required")
    require(a.min_target_sdk>=33,"Invalid target policy")
    require(not a.output.exists(),"Refusing to overwrite existing release evidence")
    before={f:digest(f) for f in paths}
    badging=run(a.android_build_tools/"aapt2.exe","dump","badging",a.apk)
    require("application-debuggable" not in badging,"Debuggable Android APK")
    cert=run(a.java_home/"bin/java.exe","-jar",a.android_build_tools/"lib/apksigner.jar","verify","--verbose","--print-certs",a.apk)
    android=check_android(badging,cert,a.android_package,a.android_signer,a.min_target_sdk)
    run(a.android_build_tools/"zipalign.exe","-c","-P","16","4",a.apk)
    with zipfile.ZipFile(a.apk) as apk:
        require(len(apk.namelist())==len(set(apk.namelist())),"Duplicate APK entries")
        libs={}
        for abi in ("arm64-v8a","x86_64"):
            entry=apk.getinfo("lib/"+abi+"/libsendnear_engine.so")
            require(0<entry.file_size<=256*1024*1024,"Unexpected native engine size")
            with apk.open(entry) as data:libs[abi]=hashlib.file_digest(data,"sha256").hexdigest()
    for f in paths[1:]:
        run(a.signtool,"verify","/pa","/all","/v",f)
        check_windows_status(windows_status(f),a.windows_signer)
    require(all(before[f]==digest(f) for f in paths),"Artifact changed during verification")
    report={"schema":1,"scope":"Artifact signature and byte verification only; not release approval","android":android,"android_native_sha256":libs,
            "artifacts":[{"name":f.name,"bytes":f.stat().st_size,"sha256":before[f]} for f in paths]}
    with a.output.open("x",encoding="utf-8") as out:json.dump(report,out,indent=2);out.write("\n")
    print("PASS release signature and artifact verification")
if __name__=="__main__":
    try:main()
    except (ValueError,OSError,subprocess.SubprocessError,KeyError,zipfile.BadZipFile) as e:
        print("RELEASE BLOCKED:",e,file=sys.stderr);sys.exit(1)
