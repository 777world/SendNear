"""Loopback-only journal authentication and publication smoke tests."""
from test_slow_link import ROOT, EXE, MIB, sha
from contextlib import closing
import hashlib
import re
import socket
import sqlite3
import subprocess
import tempfile
import time

def run(*args):
    return subprocess.check_output([str(EXE), *map(str,args)], text=True, timeout=15).strip()

def exchange(mode, local, keydir, dest, digest):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM if mode=="tcp" else socket.SOCK_DGRAM) as s:
        s.bind(("127.0.0.1",0))
        address=f"127.0.0.1:{s.getsockname()[1]}"
    server=subprocess.Popen([str(EXE),"peer","journal","serve",mode,address,str(keydir),"1",str(local/"src"),"-","-"],
                            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    try:
        line=server.stdout.readline()
        if not line.startswith("READY "):
            raise RuntimeError(line)
        client=run("peer","journal","connect",mode,address,keydir,1,"-",dest,digest)
        output=server.communicate(timeout=15)[0]
        if server.returncode or "PASS server" not in output or "PASS client" not in client:
            raise RuntimeError(output+client)
    finally:
        if server.poll() is None:
            server.kill()
            server.wait(timeout=5)

def main():
    with tempfile.TemporaryDirectory(prefix="journal-session-",dir=ROOT) as tmp:
        from pathlib import Path
        local=Path(tmp)
        keys=local/"keys"
        run("peer","init",keys)
        expected=re.fullmatch(r"FIXTURE ([0-9a-f]{64})",run("peer","fixture",local/"src",1,"journal-session"))[1]
        for mode in ("tcp","quic"):
            dest=local/(mode+".bin")
            exchange(mode,local,keys,dest,expected)
            with closing(sqlite3.connect(str(dest)+".sendnear-journal.sqlite3")) as db:
                offset, size, digest, prefix, peer=db.execute("SELECT offset,size,expected,prefix,peer FROM checkpoint").fetchone()
            if offset!=MIB or size!=MIB or digest.hex()!=expected or prefix!=digest or len(peer)!=32 or sha(dest)!=sha(local/"src"):
                raise RuntimeError("Journal or destination mismatch")
            if dest.with_name(dest.name+".sendnear-partial").exists():
                raise RuntimeError("Staging remains")
            print(f"PASS {mode} journal: committed complete file; independent SHA-256 match",flush=True)

if __name__=="__main__":
    main()
