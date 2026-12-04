"""Verify an actual offer preparation can run while discovery is in flight."""
from test_beta_discovery import ROOT,request
from pathlib import Path
import tempfile,threading,time
with tempfile.TemporaryDirectory(prefix="discovery-isolation-",dir=ROOT) as t:
    a,b=(Path(t)/x for x in ("a","b"));a.mkdir();b.mkdir()
    ai=request(a,{"op":"identity"});bi=request(b,{"op":"identity"})
    f=a/"fixture.txt";f.write_text("isolated QA only",encoding="utf-8")
    errors=[]
    def browse():
        try:request(a,{"op":"nearby"})
        except Exception as e:errors.append(str(e))
    thread=threading.Thread(target=browse);thread.start();time.sleep(.15)
    assert thread.is_alive()
    start=time.perf_counter()
    prep=request(a,{"op":"offer_prepare","card":bi["card"],"files":[{"path":str(f),"name":f.name}]})
    elapsed=(time.perf_counter()-start)*1000
    assert prep["session"] and thread.is_alive(),"Offer preparation was blocked until discovery finished"
    assert elapsed<500,elapsed
    thread.join(5);assert not errors and not thread.is_alive(),errors
    print(f"PASS authenticated offer preparation during active 1.8-second discovery: {elapsed:.1f} ms")
