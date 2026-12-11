"""RC20 physical USB-observed Wi-Fi benchmark. Never signs or installs APKs."""
from __future__ import annotations
import argparse, json, os, re, subprocess, time, uuid
from pathlib import Path
from test_beta_discovery import ROOT, request, sha

PKG = "com.sendnear.perfqa"
VERSION = "0.12.0-rc.20"
SIZE = 1073741824
ADB = Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk/platform-tools/adb.exe"
MODES = {"fast": "Fast Mode", "regular": "Regular Mode"}

def adb(serial, *args):
    return subprocess.check_output([str(ADB), "-s", serial, *args],
                                   text=True, timeout=30, encoding="utf-8", errors="replace")

def verify_device(serial):
    if serial.startswith("emulator-") or ":" in serial or "_adb-" in serial:
        raise RuntimeError("Physical USB device required")
    devices = subprocess.check_output([str(ADB), "devices", "-l"], text=True, timeout=15)
    row = next((r.split() for r in devices.splitlines() if r.split() and r.split()[0] == serial), [])
    if len(row) < 3 or row[1] != "device" or not any(x.startswith("model:") for x in row):
        raise RuntimeError("Authorized USB phone unavailable")

def preflight(serial):
    verify_device(serial)
    packages = adb(serial, "shell", "pm", "list", "packages", PKG).splitlines()
    if "package:" + PKG not in packages:
        raise RuntimeError("RC20 isolated QA package is not installed; no transfer initiated")
    info = adb(serial, "shell", "dumpsys", "package", PKG)
    if not re.search(r"\bversionName=" + re.escape(VERSION) + r"\s*$", info, re.M):
        raise RuntimeError("Expected exact RC20 QA version")
    if not re.search(r"\bversionCode=20(?:\s|$)", info):
        raise RuntimeError("Unexpected QA version code")

def app_pid(serial):
    pids = adb(serial, "shell", "pidof", PKG).split()
    if len(pids) != 1 or not pids[0].isdigit():
        raise RuntimeError("Expected one running QA app process")
    return pids[0]

def logs(serial, pid, since):
    return adb(serial, "logcat", "-d", "-T", since, "--pid=" + pid, "-v", "epoch", "-s",
               "SendNearPerf:I", "*:S").splitlines()

def events(lines):
    out = []
    for line in lines:
        m = re.search(r"SendNearPerf\s*:\s*(native receive (\d+) ms|direct destination published; (Fast Mode|Regular Mode))\s*$", line)
        if m:
            out.append((line, int(m.group(2)) if m.group(2) else m.group(3)))
    return out

def measurement(before, after, mode):
    a, b = events(before), events(after)
    if b[:len(a)] != a:
        raise RuntimeError("Log buffer changed; receiver timing cannot be attributed")
    fresh = [value for _, value in b[len(a):]]
    if len(fresh) != 2 or not isinstance(fresh[0], int) or fresh[0] <= 0 or fresh[1] != mode:
        raise RuntimeError("Expected exactly one native receive and matching direct publication mode")
    return fresh[0] / 1000

def self_test():
    a = ["1.0 I SendNearPerf: native receive 100 ms", "1.1 I SendNearPerf: direct destination published; Regular Mode"]
    b = a + ["2.0 I SendNearPerf: native receive 50000 ms", "2.1 I SendNearPerf: direct destination published; Fast Mode"]
    assert measurement(a, b, "Fast Mode") == 50
    for before, after, mode in [(a,b,"Regular Mode"),(a,b[2:],"Fast Mode"),(a,b+b[2:],"Fast Mode"),(a,a,"Fast Mode")]:
        try:
            measurement(before,after,mode)
        except RuntimeError:
            pass
        else:
            raise AssertionError("Invalid log sequence accepted")
    print("PASS receiver log timing and four invalid evidence cases")

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--serial")
    p.add_argument("--fixture", type=Path)
    p.add_argument("--mode", choices=MODES)
    p.add_argument("--preflight", action="store_true")
    p.add_argument("--self-test", action="store_true")
    a = p.parse_args()
    if a.self_test:
        self_test()
        return
    if not a.serial:
        p.error("--serial required")
    preflight(a.serial)
    if a.preflight:
        print("PASS physical USB device and exact isolated RC20 QA package")
        return
    if not a.fixture or not a.mode:
        p.error("--fixture and --mode required")
    fixture = a.fixture.resolve(strict=True)
    approved = (Path.home() / "Desktop/LocalSend-Benchmark/SendNear-Benchmark-1GiB.bin").resolve(strict=True)
    if fixture != approved or fixture.stat().st_size != SIZE:
        raise RuntimeError("Expected existing synthetic 1 GiB benchmark fixture")
    expected = sha(fixture)
    if not any(PKG + "/" in row for row in adb(a.serial, "shell", "dumpsys", "activity", "activities").splitlines() if "topResumedActivity=" in row or "mResumedActivity:" in row):
        raise RuntimeError("Open the isolated QA app, select mode and automatic destination first")
    pid = app_pid(a.serial)
    route = adb(a.serial, "shell", "ip", "-4", "addr", "show", "wlan0")
    match = re.search(r"\binet (\d+\.\d+\.\d+\.\d+)/", route)
    if not match:
        raise RuntimeError("Phone Wi-Fi IPv4 unavailable")
    address = match.group(1) + ":45843"
    name = "SN-RC20-" + a.mode + "-" + uuid.uuid4().hex[:12] + ".bin"
    target = "/sdcard/Download/SendNear/" + name
    if adb(a.serial, "shell", "test", "-e", target, ";", "echo", "$?").strip() != "1":
        raise RuntimeError("Destination is not fresh")
    root = ROOT / "verification" / ("rc20-physical-" + uuid.uuid4().hex)
    root.mkdir()
    request(root, {"op": "identity"})
    card = request(root, {"op": "fetch_identity", "address": address})["card"]
    files = [{"path": str(fixture), "name": name}]
    start = time.monotonic()
    prep = request(root, {"op": "offer_prepare", "card": card, "files": files})
    prepared = time.monotonic()
    since = adb(a.serial, "shell", "date", "+%s.%N").strip()
    if not re.fullmatch(r"\d{10}\.\d{9}", since):
        raise RuntimeError("Device timestamp unavailable")
    before = []
    print("Manual phone approval required: " + name + "; code " + prep["code"] + "; expected " + MODES[a.mode], flush=True)
    offer = time.monotonic()
    result = request(root, {"op": "offer_send", "card": card, "address": address,
                            "name": "SendNear RC20 QA", "session": prep["session"], "files": files, "direct": True})
    completed = time.monotonic()
    if result["count"] != 1:
        raise RuntimeError("Incorrect completed count")
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if adb(a.serial, "shell", "test", "-f", target, ";", "echo", "$?").strip() == "0":
            break
        time.sleep(.2)
    else:
        raise RuntimeError("Exact automatic publication missing")
    published = time.monotonic()
    if app_pid(a.serial) != pid:
        raise RuntimeError("Receiver process changed during test")
    log_deadline = time.monotonic() + 10
    while True:
        after = logs(a.serial, pid, since)
        prior, current = events(before), events(after)
        if current[:len(prior)] != prior:
            raise RuntimeError("Log buffer changed; receiver timing cannot be attributed")
        if len(current) - len(prior) >= 2 or time.monotonic() >= log_deadline:
            native = measurement(before, after, MODES[a.mode])
            break
        time.sleep(.2)
    actual = adb(a.serial, "shell", "sha256sum", target).split()[0]
    if actual.lower() != expected:
        raise RuntimeError("Independent SHA-256 mismatch")
    row = {"scope": "RC20 Windows engine to RC20 Android QA; physical Wi-Fi, USB observation",
           "mode": MODES[a.mode], "bytes": SIZE, "prepare_s": prepared-start,
           "offer_to_sender_complete_s": completed-offer,
           "offer_to_observed_publication_s": published-offer,
           "android_native_receive_s": native, "sha256_match": True, "name": name}
    (root / "result.json").write_text(json.dumps(row, indent=2), encoding="utf-8")
    print(json.dumps(row), flush=True)
    print("Synthetic file retained; timing boundaries differ from historical LocalSend results.")

if __name__ == "__main__":
    main()
