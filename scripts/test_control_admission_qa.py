"""Bounded isolated TCP control admission regression on the authorized local PC.
No live app port or user files are used.
"""
import argparse,socket,tempfile,time
from pathlib import Path
from test_beta_discovery import ROOT,request
p=argparse.ArgumentParser();p.add_argument("--host",required=True);args=p.parse_args()
with tempfile.TemporaryDirectory(prefix="control-limit-qa-",dir=ROOT/"tooling") as tmp:
    root=Path(tmp);receiver=root/"receiver";sender=root/"sender";receiver.mkdir();sender.mkdir()
    ri=request(receiver,{"op":"identity"});request(sender,{"op":"identity"})
    assert args.host in request(receiver,{"op":"local_addresses"})["addresses"]
    with socket.socket() as temp:
        temp.bind((args.host,0));port=temp.getsockname()[1]
    request(receiver,{"op":"presence_start","name":"Control admission QA","port":port})
    held=[]
    try:
        for _ in range(2):
            sock=socket.create_connection((args.host,port),timeout=2)
            held.append(sock);sock.sendall(b"S")
            time.sleep(.12)
        with socket.create_connection((args.host,port),timeout=2) as excess:
            excess.settimeout(.9)
            try:
                excess.sendall(b"S")
                assert excess.recv(1)==b"","Third control connection was not rejected"
            except ConnectionResetError:
                pass
            except socket.timeout:
                raise AssertionError("Third connection occupied a slot instead of being rejected")
        print("PASS third same-address control connection rejected while two slots occupied",flush=True)
        for sock in held:sock.close()
        held.clear()
        time.sleep(.3)
        result=request(sender,{"op":"device_probe","card":ri["card"],"addresses":[f"{args.host}:{port}"]})
        assert result.get("connected") is True,result
        print("PASS authenticated device probe succeeds after slots released",flush=True)
    finally:
        for sock in held:sock.close()
        request(receiver,{"op":"presence_stop"})
