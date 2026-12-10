from pathlib import Path
import json,sys,uuid,socket
from test_beta_discovery import ROOT,request
base=ROOT/"verification"/("uiqa-"+uuid.uuid4().hex)
root=base/"profile";peer=base/"peer";root.mkdir(parents=True);peer.mkdir()
(root/".sendnear-uiqa").write_text("isolated synthetic UI fixture")
(root/"visibility.txt").write_text("false")
(root/"animations.txt").write_text("false")
theme=sys.argv[1] if len(sys.argv)>1 else "Light"
assert theme in ("Light","Dark","Default")
if theme!="Default":(root/"appearance.txt").write_text(theme)
local_card=request(root,{"op":"identity"})["card"]
card=request(peer,{"op":"identity"})["card"]
request(root,{"op":"pair","card":card})
request(peer,{"op":"pair","card":local_card})
fixture=base/"sample.txt";fixture.write_bytes(b"UI test only")
intent={"op":"offer_send","card":card,"address":"127.0.0.1:45843","name":"UI QA","session":"1"*32,"direct":True,"files":[{"path":str(fixture),"name":fixture.name}]}
jobs=[]
for i in range(2):
    source=base/f"queued-{i}.txt";source.write_text("synthetic queue")
    req=dict(intent,files=[{"path":str(source),"name":source.name}])
    jobs.append(request(root,{"op":"queue_enqueue","request_json":json.dumps(req)})["id"])
with socket.socket() as closed:
    closed.bind(("127.0.0.1",0));address=f"127.0.0.1:{closed.getsockname()[1]}"
    try:request(root,{"op":"send","listen":False,"address":address,"files":[{"path":str(fixture),"name":fixture.name}]})
    except RuntimeError:pass
assert request(root,{"op":"transfer_history","limit":1})["attempts"][0]["state"]=="failed"
# A synthetic received package; no execution or installation in Windows QA.
folder=root/"received"/("a"*32);folder.mkdir(parents=True)
(folder/"sample-package.apk").write_bytes(b"synthetic APK-shaped filename only")
(folder/"received-note.txt").write_text("isolated received file")
source=peer/"recovery-fixture.bin"
with source.open("wb") as f:
    for i in range(12):f.write(bytes([i])*4*1024*1024)
plan=request(peer,{"op":"checkpoint_plan","path":str(source),"name":source.name})
def free_address():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        return f"127.0.0.1:{sock.getsockname()[1]}"
state={"root":str(root),"base":str(base),"jobs":jobs,"peer":str(peer),"source":str(source),
       "plan":plan,"address":free_address(),"resume_address":free_address()}
(ROOT/"tooling/uiqa-current.json").write_text(json.dumps(state))
print(json.dumps(state))
