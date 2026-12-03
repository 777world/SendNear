"""PC-only actual DNS-SD discovery + reciprocal authenticated file transfer."""
import argparse,ctypes,hashlib,json,os,subprocess,sys,socket,tempfile,time
from pathlib import Path
ROOT=Path(__file__).resolve().parent.parent
DLL=ROOT/"experiments/transfer-bench/target/release/sendnear_engine.dll"
def request(root,req):
    native=ctypes.CDLL(str(DLL)).sendnear_app_request
    native.argtypes=(ctypes.c_char_p,ctypes.c_size_t,ctypes.c_char_p,ctypes.c_size_t,ctypes.c_void_p,ctypes.c_size_t)
    native.restype=ctypes.c_int
    a=str(root).encode();b=json.dumps(req).encode();out=ctypes.create_string_buffer(65536)
    n=native(a,len(a),b,len(b),out,len(out))
    if n<=0:raise RuntimeError("Native ABI failure")
    result=json.loads(out.raw[:n])
    if not result["ok"]:raise RuntimeError(result["error"])
    return result["data"]
def sha(p):
    with open(p,"rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
def trial(a,b,host,source_is_listener):
    with socket.socket() as sock:
        sock.bind((host,0));endpoint=f"{host}:{sock.getsockname()[1]}"
    files=[]
    for name,data in (("empty.txt",b""),("Document.txt",b"actual data"*913),("Photo.bin",os.urandom(131073))):
        path=a/name;path.write_bytes(data);files.append({"path":str(path),"name":name})
    listener=a if source_is_listener else b
    client=b if source_is_listener else a
    lr="send" if source_is_listener else "receive"
    cr="receive" if source_is_listener else "send"
    listen_req={"op":lr,"listen":True,"address":endpoint}
    if lr=="send":listen_req["files"]=files
    proc=subprocess.Popen([sys.executable,str(Path(__file__).resolve()),"--worker",str(listener),json.dumps(listen_req)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    try:
        time.sleep(1)
        candidates=request(client,{"op":"discover","role":cr})["addresses"]
        if endpoint not in candidates:raise RuntimeError(f"Expected endpoint not discovered (returned {len(candidates)} candidates)")
        req={"op":cr,"listen":False,"address":endpoint}
        if cr=="send":req["files"]=files
        result=request(client,req)
        out,err=proc.communicate(timeout=20)
        if proc.returncode:raise RuntimeError(err)
        listener_result=json.loads(out.strip())
        rx=result if cr=="receive" else listener_result
        tx=listener_result if lr=="send" else result
        if rx["count"]!=len(files) or tx["count"]!=len(files):raise RuntimeError("File count mismatch")
        for f in files:
            if sha(Path(rx["directory"])/f["name"])!=sha(Path(f["path"])):raise RuntimeError("SHA-256 mismatch")
        print(f"PASS DNS-SD found paired {lr} listener; {len(files)} files independently verified; initiator={cr}",flush=True)
    finally:
        if proc.poll() is None:proc.kill();proc.wait(timeout=5)
def main():
    if len(sys.argv)>1 and sys.argv[1]=="--worker":
        print(json.dumps(request(Path(sys.argv[2]),json.loads(sys.argv[3]))),flush=True);return
    p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="discovery-beta-",dir=ROOT) as tmp:
        a=Path(tmp)/"a";b=Path(tmp)/"b";a.mkdir();b.mkdir()
        if args.host not in request(a,{"op":"local_addresses"})["addresses"]:raise RuntimeError("Host address is not a local private interface")
        x=request(a,{"op":"identity"});y=request(b,{"op":"identity"})
        request(a,{"op":"pair","card":y["card"]});request(b,{"op":"pair","card":x["card"]})
        trial(a,b,args.host,False);trial(a,b,args.host,True)
        request(a,{"op":"forget"});request(b,{"op":"forget"})
        print("PASS both DNS-SD/TLS connection roles; temporary identities and files removed.",flush=True)
if __name__=="__main__":main()
