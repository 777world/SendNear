"""Explicit release signing. Never create a production key or use the internal key."""
import argparse,hashlib,os,re,subprocess,tempfile
from pathlib import Path
from build_android_preview import ROOT,APP,BT,ENV
from verify_release_artifacts import check_android
def run(*args):
    return subprocess.check_output([str(x) for x in args],stderr=subprocess.STDOUT,text=True,env=ENV,timeout=120)
def certificate(apk):
    output=run(BT/"apksigner.bat","verify","--verbose","--print-certs",apk)
    found=re.findall(r"Signer #\d+ certificate SHA-256 digest: ([a-fA-F0-9]{64})",output)
    if len(found)!=1 or "Verified using v2 scheme (APK Signature Scheme v2): true" not in output:
        raise RuntimeError("Expected one verified APK v2 signer")
    return found[0].lower()
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--expected-signer",required=True,help="Previously recorded release certificate SHA-256")
    p.add_argument("--keystore",required=True,type=Path)
    p.add_argument("--alias",required=True)
    p.add_argument("--application-id",required=True)
    p.add_argument("--min-target-sdk",type=int,required=True)
    a=p.parse_args()
    if a.application_id.endswith(".preview") or a.min_target_sdk<33:raise SystemExit("Production identity and target policy required")
    expected=a.expected_signer.replace(":","").lower()
    if not re.fullmatch(r"[a-f0-9]{64}",expected):raise SystemExit("Invalid expected signer fingerprint")
    key=a.keystore.resolve(strict=True)
    if key.is_relative_to(ROOT.resolve()):raise SystemExit("Release key must be outside the source tree")
    if not all(os.environ.get(n) for n in ("SENDNEAR_RELEASE_STORE_PASSWORD","SENDNEAR_RELEASE_KEY_PASSWORD")):
        raise SystemExit("Release signing credentials must be provided in the local environment")
    internal=APP/"build/SendNear-Internal.apk"
    if not internal.is_file():raise SystemExit("Internal signer reference APK required")
    if certificate(internal)==expected:raise SystemExit("Internal signing certificate is forbidden")
    folder=APP/"build/release-candidate"
    source=folder/"SendNear-ReleaseCandidate-unsigned.apk"
    dest=folder/"SendNear-ReleaseCandidate.apk"
    if not source.is_file() or dest.exists():raise SystemExit("Unsigned candidate missing or signed output already exists")
    badging=run(BT/"aapt2.exe","dump","badging",source)
    if "application-debuggable" in badging or f"package: name='{a.application_id}'" not in badging:
        raise SystemExit("Unexpected manifest or debuggable candidate")
    # apksigner reads passwords from named environment variables, not command arguments.
    with tempfile.TemporaryDirectory(prefix="sign-",dir=folder) as t:
        tmp=Path(t)/"candidate.apk"
        try:
            run(BT/"apksigner.bat","sign","--ks",key,"--ks-key-alias",a.alias,
                "--ks-pass","env:SENDNEAR_RELEASE_STORE_PASSWORD","--key-pass","env:SENDNEAR_RELEASE_KEY_PASSWORD",
                "--out",tmp,source)
            if certificate(tmp)!=expected:raise RuntimeError("Release signer does not match the pinned identity")
            signed_badging=run(BT/"aapt2.exe","dump","badging",tmp)
            cert_output=run(BT/"apksigner.bat","verify","--verbose","--print-certs",tmp)
            check_android(signed_badging,cert_output,a.application_id,expected,a.min_target_sdk)
            run(BT/"zipalign.exe","-c","-P","16","4",tmp)
        except subprocess.CalledProcessError:
            raise RuntimeError("Signing or verification failed; no artifact published") from None
        with tmp.open("rb") as f:digest=hashlib.file_digest(f,"sha256").hexdigest()
        tmp.rename(dest)
    print("Verified release candidate SHA-256:",digest)
    print("Signer SHA-256:",expected)
    print("Candidate is not a public release.")
if __name__=="__main__":main()
