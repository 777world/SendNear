"""Slow synthetic TLS relay used only to exercise real UI pause controls."""
from pathlib import Path
import argparse,json,socket,threading,time,sys
from test_beta_discovery import ROOT,request,sha
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--slow",action="store_true")
    args=parser.parse_args()
    state=json.loads((ROOT/"tooling/uiqa-current.json").read_text())
    address=state["address"] if args.slow else state["resume_address"]
    listener=None;thread=None
    if args.slow:
        listener=socket.socket()
        listener.bind(("127.0.0.1",0));listener.listen(1);listener.settimeout(20)
        target=("127.0.0.1",int(address.rsplit(":",1)[1]))
        address=f"127.0.0.1:{listener.getsockname()[1]}"
        def relay():
            a=b=None
            try:
                a,_=listener.accept();b=socket.create_connection(target,timeout=10)
                a.settimeout(20);b.settimeout(20)
                def reverse():
                    try:
                        while buf:=b.recv(65536):a.sendall(buf)
                    except OSError:pass
                t=threading.Thread(target=reverse,daemon=True);t.start()
                while buf:=a.recv(65536):
                    b.sendall(buf);time.sleep(len(buf)/(8*1024*1024))
            except OSError:pass
            finally:
                for sock in (a,b):
                    if sock:
                        try:sock.shutdown(socket.SHUT_RDWR)
                        except OSError:pass
                        sock.close()
                listener.close()
        thread=threading.Thread(target=relay,daemon=True);thread.start()
    try:
        result=request(Path(state["peer"]),dict(state["plan"],op="checkpoint_send",path=state["source"],address=address))
        if args.slow:raise AssertionError("Expected UI pause to interrupt slow sender")
        target=Path(state["root"])/"received"/state["plan"]["recovery_id"]/state["plan"]["name"]
        assert result["resumed_bytes"]>=4*1024*1024,result
        assert sha(target)==sha(Path(state["source"]))
        print("PASS resumed via actual UI receiver, retained bytes",result["resumed_bytes"],"SHA-256 identical",flush=True)
    except RuntimeError as exc:
        if not args.slow:raise
        print("Slow sender stopped:",str(exc),flush=True)
    finally:
        if thread:thread.join(5)
if __name__=="__main__":main()
