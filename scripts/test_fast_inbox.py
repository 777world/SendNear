"""Regression: read-only local inbox cannot starve a serialized discovery or transfer request."""
from pathlib import Path
from test_beta_discovery import ROOT,request
import tempfile,threading,time,statistics
with tempfile.TemporaryDirectory(prefix="inbox-qa-",dir=ROOT) as t:
    root=Path(t)
    request(root,{"op":"identity"})
    error=[]
    def scan():
        try:request(root,{"op":"nearby"})
        except Exception as e:error.append(str(e))
    thread=threading.Thread(target=scan)
    thread.start()
    time.sleep(.1)
    samples=[]
    for _ in range(30):
        start=time.perf_counter()
        assert request(root,{"op":"offer_inbox"})["offers"]==[]
        samples.append((time.perf_counter()-start)*1000)
        time.sleep(.025)
    assert thread.is_alive(),"test did not overlap discovery"
    thread.join(10)
    assert not thread.is_alive() and not error,error
    print(f"PASS 30 inbox reads concurrent with discovery; median {statistics.median(samples):.2f} ms, max {max(samples):.2f} ms; no lock errors",flush=True)
