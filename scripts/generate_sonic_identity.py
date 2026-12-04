"""Original SendNear sonic identity. Deterministic additive synthesis, no samples.
Five related glass/wood timbres + incoming cue; 48 kHz mono PCM.
"""
from pathlib import Path
import math, wave, struct, hashlib, json
root=Path(__file__).resolve().parents[1]
out=root/"assets"/"sounds";out.mkdir(parents=True,exist_ok=True)
SR=48000
# Each event: duration, (onset, pitch, amplitude, decay), peak.
events={
 "received":(.78,[(0,440,.76,.18),(.083,660,.68,.23),(.18,880,.58,.28)],.58),
 "sent":(.48,[(0,660,.66,.13),(.071,880,.45,.17)],.48),
 "connected":(.65,[(0,392,.62,.16),(.075,587.33,.59,.21),(.15,784,.47,.24)],.52),
 "failed":(.65,[(0,523.25,.65,.19),(.145,415.30,.55,.23)],.50),
 "disconnected":(.49,[(0,587.33,.43,.16),(.095,392,.45,.16)],.40),
 "incoming":(.52,[(0,440,.53,.14),(.14,587.33,.51,.17)],.46),
}
def tone(t,f,d):
    if t<0:return 0.
    attack=1-math.exp(-t/.014)
    env=attack*math.exp(-t/d)
    phase=2*math.pi*f*t
    # Rounded fundamental, soft inharmonic sheen and a brief mallet body.
    return env*(.82*math.sin(phase+.045*math.sin(2*phase)*math.exp(-t/.075))+
        .19*math.sin(phase*2.003)*math.exp(-t/.13)+.075*math.sin(phase*3.01)*math.exp(-t/.065)+
        .045*math.sin(phase*4.17)*math.exp(-t/.035))
manifest={}
for name,(duration,notes,peak) in events.items():
    y=[]
    for i in range(round(SR*duration)):
        t=i/SR
        dry=sum(g*tone(t-on,f,d) for on,f,g,d in notes)
        ambience=sum(g*.09*tone(t-on-.041,f,d*1.1)+g*.045*tone(t-on-.089,f,d*1.2) for on,f,g,d in notes)
        fade=min(1,t/.008,max(0,(duration-t)/.045))
        y.append((dry+ambience)*fade)
    m=max(map(abs,y));samples=[round(v/m*peak*32767) for v in y]
    file=out/(name+".wav")
    with wave.open(str(file),"wb") as f:f.setnchannels(1);f.setsampwidth(2);f.setframerate(SR);f.writeframes(struct.pack("<"+"h"*len(samples),*samples))
    manifest[name]={"seconds":duration,"peak_dbfs":round(20*math.log10(peak),2),"sha256":hashlib.sha256(file.read_bytes()).hexdigest()}
    # identical byte content on both clients
    for dest in [root/"apps/android-preview/res/raw",root/"apps/windows-preview/Assets/Sounds"]:
        dest.mkdir(parents=True,exist_ok=True);(dest/file.name).write_bytes(file.read_bytes())
(out/"manifest.json").write_text(json.dumps(manifest,indent=2)+"\n",encoding="utf-8")
print(json.dumps(manifest,indent=2))
