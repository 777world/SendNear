"""Recreate multi-resolution Windows ICO from the exact approved SVG master.
Build-time renderer only; no new app runtime dependency."""
import hashlib,struct,sys
from pathlib import Path
from PIL import Image
ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/"tooling/brand-render"))
import resvg_py
def main():
    source=ROOT/"branding/approved-vector/icon-dark.svg"
    data=source.read_bytes()
    if hashlib.sha256(data).hexdigest()!="b73f137bb3e0ee62704ee0fb663cae2c46b75c78e94fe7204997c32adef677ab":
        raise RuntimeError("Official icon SVG mismatch")
    sizes=[16,20,24,32,40,48,64,128,256]
    pngs=[bytes(resvg_py.svg_to_bytes(svg_string=data.decode(),width=s,height=s,skip_system_fonts=True)) for s in sizes]
    offset=6+16*len(sizes)
    table=bytearray(struct.pack("<HHH",0,1,len(sizes)))
    for s,png in zip(sizes,pngs):
        table+=struct.pack("<BBBBHHII",s%256,s%256,0,0,1,32,len(png),offset)
        offset+=len(png)
    dest=ROOT/"apps/windows-preview/Assets/SendNear.ico"
    dest.write_bytes(table+b"".join(pngs))
    with Image.open(dest) as im:
        if im.ico.sizes()!={(s,s) for s in sizes}:raise RuntimeError("ICO sizes mismatch")
        for s in sizes:
            frame=im.ico.getimage((s,s))
            if frame.size!=(s,s):raise RuntimeError("Invalid frame")
    print("Approved vector rendered to 9 verified Windows ICO frames; "+str(dest),flush=True)
if __name__=="__main__":main()
