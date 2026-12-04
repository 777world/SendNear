"""Live QR handshake with real local TLS, wrong token, wrong cert, replay and no trust."""
import argparse, socket, tempfile, time
from pathlib import Path
from test_beta_discovery import ROOT, request

def fail(fn):
    try:fn()
    except RuntimeError:return
    raise AssertionError("Unauthorized connection succeeded")
def trial(a,b,c,host):
    with socket.socket() as sock:sock.bind((host,0));port=sock.getsockname()[1]
    request(a,{"op":"presence_start","name":"QA display","port":port})
    try:
        qr=request(a,{"op":"qr_open","name":"QA display"})
        raw=qr["code"];token=qr["token"];assert raw.startswith("SN2:")
        assert request(a,{"op":"qr_status","token":token})["state"]=="waiting"
        q={"op":"qr_connect","name":"QA scanner","port":45843,"code":raw}
        fail(lambda:request(a,q))
        fail(lambda:request(b,dict(q,code=raw.replace(token,"0"*32,1))))
        cqr=raw.rsplit(":",1)[0]+":"+("A"*20)
        fail(lambda:request(b,dict(q,code=cqr)))
        assert request(a,{"op":"qr_status","token":token})["state"]=="waiting"
        scan=request(b,q)["device"];hostid=request(a,{"op":"identity"});scannerid=request(b,{"op":"identity"})
        assert scan["id"]==hostid["fingerprint"] and scan["name"]=="QA display"
        ack=request(a,{"op":"qr_status","token":token})
        assert ack["state"]=="connected" and ack["device"]["id"]==scannerid["fingerprint"]
        assert ack["device"]["name"]=="QA scanner"
        fail(lambda:request(c,q))
        assert request(b,q)["device"]["id"]==hostid["fingerprint"]
        request(a,{"op":"qr_close","token":token})
        fail(lambda:request(b,q))
        assert request(a,{"op":"qr_status","token":token})["state"]=="expired"
        for p in (a,b,c):assert request(p,{"op":"identity"})["peer"] is None
        print("PASS QR mutual TLS, both device acknowledgments, tampered token/certificate, self-scan, second identity, closed token rejected; no persistent trust",flush=True)
    finally:request(a,{"op":"presence_stop"})
if __name__=="__main__":
    p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="qr-live-qa-",dir=ROOT) as t:
        a,b,c=(Path(t)/x for x in "abc")
        for x in (a,b,c):x.mkdir()
        trial(a,b,c,args.host);trial(b,a,c,args.host)
