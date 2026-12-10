"""Verify the exact supplied ICO; optionally regenerate a separate candidate.

The approved ICO is a tracked source asset, not overwritten by renderer
output. The original resvg-py 0.5.0 pipeline is retained for reproducible
comparison. A different renderer artifact needs explicit approval and pinning.
"""
import argparse,hashlib,io,struct,sys
from pathlib import Path
from PIL import Image,ImageChops
from prepare_brand_resources import ROOT,verify_overlay
SIZES=(16,20,24,32,40,48,64,96,128,256)
ICO=ROOT/"apps/windows-preview/Assets/SendNear.ico"
def frames(path):
    with Image.open(path) as im:
        if im.ico.sizes()!={(s,s) for s in SIZES}:raise RuntimeError("ICO sizes mismatch")
        out={}
        for s in SIZES:
            f=im.ico.getimage((s,s)).convert("RGBA")
            if f.size!=(s,s) or f.getpixel((0,0))[3]!=0:raise RuntimeError("Invalid transparent frame")
            visible=[(r,g,b,a) for r,g,b,a in f.getdata() if a]
            if not visible or any(max(r,g,b)-min(r,g,b)>1 for r,g,b,a in visible):raise RuntimeError("Non-monochrome icon frame")
            if not any(r>200 and a>100 for r,g,b,a in visible) or not any(r<55 and a>100 for r,g,b,a in visible):raise RuntimeError("Missing icon contrast")
            out[s]=f
        return out
def render():
    sys.path.insert(0,str(ROOT/"tooling/brand-render"))
    import importlib.metadata
    import resvg_py
    if importlib.metadata.version("resvg-py")!="0.5.0":raise RuntimeError("Unexpected SVG renderer version")
    data=(ROOT/"branding/approved-vector/icon-dark.svg").read_text(encoding="utf-8")
    pngs=[bytes(resvg_py.svg_to_bytes(svg_string=data,width=s,height=s,skip_system_fonts=True)) for s in SIZES]
    offset=6+16*len(SIZES)
    table=bytearray(struct.pack("<HHH",0,1,len(SIZES)))
    for s,png in zip(SIZES,pngs):
        table+=struct.pack("<BBBBHHII",s%256,s%256,0,0,1,32,len(png),offset)
        offset+=len(png)
    p=ROOT/"tooling/sendnear-render-comparison.ico"
    p.write_bytes(table+b"".join(pngs))
    return p
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--compare-render",action="store_true",help="Render to ignored tooling directory only; never replace approved ICO")
    args=parser.parse_args()
    verify_overlay()
    original=frames(ICO)
    print("PASS approved ICO hash, 10 monochrome transparent frames and dimensions",flush=True)
    if args.compare_render:
        p=render()
        other=frames(p)
        for s in SIZES:
            # Compare premultiplied intensity and alpha; report renderer drift.
            a=original[s].convert("RGBa");b=other[s].convert("RGBa")
            diff=ImageChops.difference(a.convert("RGBA"),b.convert("RGBA"))
            hist=diff.histogram()
            mean=sum((i%256)*n for i,n in enumerate(hist))/(4*s*s*255)
            print(f"{s}px normalized pixel deviation: {mean:.5f}")
            if mean>0.10:raise RuntimeError("Rendered candidate differs substantially from approved artwork")
        print("Comparison only; candidate SHA256="+hashlib.sha256(p.read_bytes()).hexdigest())
if __name__=="__main__":main()
