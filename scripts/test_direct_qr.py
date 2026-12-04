from test_android_ui_smoke import adb, verify_target, snapshot, wait_for, tap, PACKAGE
from pathlib import Path
import time
root=Path(__file__).resolve().parents[1]
verify_target()
assert b"ServiceRecord" not in adb("shell","dumpsys","activity","services",PACKAGE)
adb("shell","am","force-stop",PACKAGE)
adb("shell","am","start","-W","-n",PACKAGE+"/.MainActivity")
wait_for("Show pairing code",enabled=True)
tap("Send")
tap("Scan a pairing code")
wait_for("SendNear live connection QR code")
wait_for("Scan QR code",enabled=True)
ns=snapshot()
assert not any(n.get("text") in ("Enter local address","Show my QR code","Scan another device's QR code") for n in ns)
(root/"tooling/direct-qr-avd.png").write_bytes(adb("exec-out","screencap","-p"))
dump=adb("shell","dumpsys","window","windows").decode(errors="replace")
assert "screenBrightness=1.0" in dump or "screenBrightness=1.00" in dump, "Full brightness not found"
print("PASS direct live QR, scan button and max window brightness; no options list",flush=True)
tap("Scan QR code")
time.sleep(.6)
activities=adb("shell","dumpsys","activity","activities").decode(errors="replace")
assert "QrScanActivity" in activities,"Scanner not opened"
print("PASS Scan action opens native QR scanner activity",flush=True)
adb("shell","input","keyevent","4")
time.sleep(.6)
