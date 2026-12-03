"""Derive Android header vectors from hash-verified official outlined lockups.
Launcher XML comes from the original kit. No replacement artwork."""
from pathlib import Path
import hashlib,re,xml.etree.ElementTree as ET
ROOT=Path(__file__).resolve().parent.parent
BRAND=ROOT/"branding/approved-vector"
RES=ROOT/"apps/android-preview/res"
NS="http://schemas.android.com/apk/res/android"
ET.register_namespace("android",NS)
def attr(**kw):return {"{"+NS+"}"+k:str(v) for k,v in kw.items()}
def convert(source,dest):
    svg=ET.parse(source).getroot()
    v=ET.Element("vector",attr(width="736dp",height="144dp",viewportWidth=736,viewportHeight=144))
    def walk(node,parent,inherited=None):
        a=dict(inherited or {});a.update(node.attrib);kind=node.tag.split("}")[-1]
        if kind=="g":
            tr=node.get("transform","")
            t=re.search(r"translate\(([^)]+)\)",tr);s=re.search(r"scale\(([^)]+)\)",tr)
            xy=t.group(1).split() if t else ["0","0"];sc=s.group(1).split() if s else ["1","1"]
            if len(xy)==1:xy.append("0")
            if len(sc)==1:sc.append(sc[0])
            g=ET.SubElement(parent,"group",attr(translateX=xy[0],translateY=xy[1],scaleX=sc[0],scaleY=sc[1]))
            for child in node:walk(child,g,{k:a[k] for k in ["fill","stroke"] if k in a})
        elif kind=="path":
            p=parent
            if node.get("transform"):
                m=re.fullmatch(r"translate\(([^ ]+) ([^)]+)\)",node.get("transform"))
                if not m:raise ValueError("Unexpected path transform")
                p=ET.SubElement(parent,"group",attr(translateX=m[1],translateY=m[2]))
            fill=a.get("fill","none")
            attrs=attr(pathData=node.attrib["d"],fillColor="#00000000" if fill=="none" else fill)
            if a.get("stroke","none")!="none":
                attrs.update(attr(strokeColor=a["stroke"],strokeWidth=a.get("stroke-width","1"),strokeLineCap=a.get("stroke-linecap","butt"),strokeLineJoin=a.get("stroke-linejoin","miter")))
            ET.SubElement(p,"path",attrs)
        else:raise ValueError("Unsupported SVG node "+kind)
    for child in svg:walk(child,v)
    ET.ElementTree(v).write(dest,encoding="utf-8",xml_declaration=True)
def main():
    for name,digest in [
        ("dark","65cfc883bdff6a5a2bb8ac887e26f2282267f088bc6d43eb1a7a0135dd058519"),
        ("light","a65d70613d963800c5d1cd7e164f0e2d8bba0c87f1d0ab3de2d6aa90306ee319")]:
        p=BRAND/f"lockup-horizontal-{name}.svg"
        if hashlib.sha256(p.read_bytes()).hexdigest()!=digest:raise RuntimeError("Official lockup mismatch")
        convert(p,RES/"drawable"/f"sendnear_lockup_{name}.xml")
    # Restore the exact kit XML bytes (the copied files originally lacked final LF).
    expected={
        "drawable/ic_sendnear_foreground.xml":"cbe340f65b0aeb7583ed4a757483819e25151c6292da522f2fa4ee216b4564c7",
        "drawable/ic_sendnear_monochrome.xml":"2a971ceed86d87d2c52f370849bcf10149e688d5aa75b551201dc6ef5403359d",
        "values/sendnear_icon_colors.xml":"a1d9feaa7254b8fafd48467512d659c35574c068142239fcca1d49d4940a99d3",
    }
    for api,digest in [("26","c337833969f33e2772d646758019dd6d877562dada90b779432f35a293bf1496"),("33","3ccbdcbba275f0994efb26e27fa3c82bb5cc1ed94300b34d65893d484728acc1")]:
        for n in ["ic_launcher","ic_launcher_round"]:expected[f"mipmap-anydpi-v{api}/{n}.xml"]=digest
    for path,digest in expected.items():
        p=RES/path;data=p.read_bytes().rstrip(b"\r\n")+b"\n"
        if "monochrome.xml" in path:data=data.replace(b"#FFFFFFFF",b"#FF000000")
        if hashlib.sha256(data).hexdigest()!=digest:raise RuntimeError("Official launcher resource mismatch: "+path)
        p.write_bytes(data)
    print("Official SVG and 7 launcher XML resources verified",flush=True)
if __name__=="__main__":main()
