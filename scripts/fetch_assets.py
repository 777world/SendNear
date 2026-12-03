"""Restore only pinned third-party build dependencies. Verify SHA-256 before use."""
from pathlib import Path
from urllib.request import urlopen
import hashlib,json,shutil
R=Path(__file__).resolve().parent.parent
D=R/"tooling/winner-assets"
manifest=json.loads((D/"manifest.json").read_text(encoding="utf-8"))
licenses={"SpaceGrotesk.ttf":"spacegrotesk-OFL.txt","IBMPlexSans.ttf":"ibmplexsans-OFL.txt","IBMPlexMono.ttf":"ibmplexmono-OFL.txt"}
for name,entry in manifest.items():
    p=D/name
    if p.exists():data=p.read_bytes()
    else:
        with urlopen(entry["source"],timeout=40) as response:data=response.read(4*1024*1024+1)
    if len(data)>4*1024*1024 or hashlib.sha256(data).hexdigest()!=entry["sha256"]:
        raise RuntimeError("Pinned asset mismatch: "+name)
    if not p.exists():p.write_bytes(data)
    if name in licenses:
        for target in (R/"apps/windows-preview/Assets/Fonts",R/"apps/android-preview/assets/fonts"):
            target.mkdir(parents=True,exist_ok=True)
            shutil.copy2(p,target/name)
            shutil.copy2(D/licenses[name],target/licenses[name])
    print("Verified",name)
