"""Fail-closed verification of the owner-approved monochrome asset overlay.

The supplied vectors preserve nested transforms and even-odd paths. Do not
regenerate them with the former lossy SVG converter or normalize their bytes.
"""
from pathlib import Path, PurePosixPath
import hashlib,json,stat,xml.etree.ElementTree as ET
ROOT=Path(__file__).resolve().parent.parent
MANIFEST=ROOT/"branding/approved-vector-sha256.json"
MANIFEST_SHA256="38ea6294a3c7a7e47f9ff3b6020fac1b6b84fa10cc5b155de49b32d85adb29a0"
NS="{http://schemas.android.com/apk/res/android}"
RES=ROOT/"apps/android-preview/res"
def digest(data):return hashlib.sha256(data).hexdigest()
def checked_file(relative):
    rel=PurePosixPath(relative)
    if rel.is_absolute() or any(part in ("..",".") for part in rel.parts) or rel.as_posix()!=relative:
        raise RuntimeError("Invalid brand path")
    p=ROOT
    for part in rel.parts:
        p=p/part
        s=p.lstat()
        if p.is_symlink() or getattr(s,"st_file_attributes",0)&0x400:
            raise RuntimeError("Linked brand path: "+relative)
    if not stat.S_ISREG(s.st_mode):raise RuntimeError("Not a regular brand file: "+relative)
    return p
def verify_overlay():
    data=checked_file("branding/approved-vector-sha256.json").read_bytes()
    if digest(data)!=MANIFEST_SHA256:raise RuntimeError("Approved branding manifest mismatch")
    expected=json.loads(data)
    if len(expected)!=31:raise RuntimeError("Approved brand inventory mismatch")
    for relative,sha in expected.items():
        if digest(checked_file(relative).read_bytes())!=sha:
            raise RuntimeError("Approved branding asset mismatch: "+relative)
    for name in ("dark","light"):
        master=ROOT/f"branding/approved-vector/lockup-horizontal-{name}.svg"
        copy=ROOT/f"apps/windows-preview/Assets/lockup-horizontal-{name}.svg"
        if master.read_bytes()!=copy.read_bytes():raise RuntimeError("Windows lockup differs from master")
        mark=ROOT/f"apps/windows-preview/Assets/request-mark-{name}.svg"
        symbol=ROOT/f"branding/approved-vector/symbol-{name}.svg"
        # Request marks have separately approved framing; both remain independently pinned.
        v=ET.parse(RES/"drawable"/f"sendnear_lockup_{name}.xml").getroot()
        if (v.attrib[NS+"viewportWidth"],v.attrib[NS+"viewportHeight"])!=("740","158") or not any(p.get(NS+"fillType")=="evenOdd" for p in v.iter("path")):
            raise RuntimeError("Approved lockup geometry mismatch")
    return expected
def notification_bytes():
    # Square 24dp alpha-only system icon. Center the approved 208x148
    # white request artwork in a 208x208 viewbox without scaling either axis.
    data=(RES/"drawable/sendnear_request_mark.xml").read_bytes()
    for old,new in ((b'android:width="208dp"',b'android:width="24dp"'),(b'android:height="148dp"',b'android:height="24dp"'),(b'android:viewportHeight="148"',b'android:viewportHeight="208"'),(b'android:translateY="-53"',b'android:translateY="-23"')):
        if data.count(old)!=1:raise RuntimeError("Unexpected notification source geometry")
        data=data.replace(old,new,1)
    return data
def main():
    verify_overlay()
    p=checked_file("apps/android-preview/res/drawable/ic_sendnear_notification.xml")
    if p.read_bytes()!=notification_bytes():raise RuntimeError("Notification vector differs from approved source derivation")
    for name,expected in (
        ("apps/android-preview/res/drawable/ic_project_github.xml","6e54280fd7b353a704a4d5b12c8f171d2885832794eff6f9eb9ce4d14eacbbb1"),
        ("apps/android-preview/assets/licenses/Octicons-LICENSE.txt","da259c8bd0de62713ccdcf88910aebca810644f98c2c912bad814fc79ea778df"),
    ):
        if digest(checked_file(name).read_bytes())!=expected:raise RuntimeError("Project icon/license mismatch: "+name)
    print("PASS 31 exact approved assets, canonical Windows copies, vector geometry and derived notification",flush=True)
if __name__=="__main__":main()
