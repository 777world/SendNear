"""Guard SendNear's approved default dark identity across both native clients."""
from pathlib import Path
import json,re
ROOT=Path(__file__).resolve().parents[1]
p=json.loads((ROOT/"branding/official-dark.json").read_text(encoding="utf-8"))
expected={"name":"SendNear Official Dark","surface":"131311","raised":"1B1A17","sunken":"201F1B","line":"2E2C27","ink":"F3F0E9","secondary":"A49D91","muted":"8B8375","accent":"C6D2E5","accentSoft":"282F3A","accentInk":"101820"}
assert p==expected,"Official palette changed; requires explicit brand approval"
windows=ROOT/"apps/windows-preview";android=ROOT/"apps/android-preview/src/com/sendnear/preview"
cs=(windows/"OfficialDark.cs").read_text(encoding="utf-8")
java=(android/"OfficialDark.java").read_text(encoding="utf-8")
for k,v in p.items():
    if k=="name":continue
    n=k[0].upper()+k[1:]
    assert re.search(rf"\b{n}\s*=\s*0x{v};",cs,re.I),k
    assert re.search(rf"\b{n}\s*=\s*0xff{v};",java,re.I),k
w=(windows/"MainWindow.xaml.cs").read_text(encoding="utf-8")
a=(android/"MainActivity.java").read_text(encoding="utf-8")
for k in ("surface","raised","sunken","line","ink","secondary","muted"):
    n=k[0].upper()+k[1:]
    assert f'(true,"{k}")=>OfficialDark.{n}' in w,k
for field,n in (("bg","Surface"),("panel","Raised"),("sunken","Sunken"),("line","Line"),("fg","Ink"),("muted","Secondary")):
    assert f'{field}=dark?OfficialDark.{n}:' in a,n
assert '("Slate",true,"accent")=>OfficialDark.Accent' in w
assert '("Slate",true,"accentSoft")=>OfficialDark.AccentSoft' in w
assert 'accent=dark?OfficialDark.Accent:' in a and 'accentSoft=dark?OfficialDark.AccentSoft:' in a
assert 'Pref("appearance","Dark")' in w and 'Pref("oled","false")' in w and 'Pref("accent","Slate")' in w
assert 'getInt("theme_mode",2)' in a and 'getBoolean("oled",false)' in a and 'getString("accent","Slate")' in a
assert 'getBoolean("oled",true)' not in a and 'Pref("oled","true")' not in w
print("PASS official dark palette, default selection and cross-platform color bindings")
