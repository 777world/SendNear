"""Reproducible process-kill/reconnect test. Dedicated SendNear emulator only."""
from test_emulator_files import ROOT, EXE, NATIVE, ADB, SERIAL, run, adb, digest, sha, remote_sha, free_port
import argparse
from pathlib import Path
import subprocess
import tempfile
import time
import uuid
import re

CHUNK = 1048576

def stop(proc):
    if proc is not None and proc.poll() is None:
        proc.kill()
        proc.wait(timeout=10)

def session(mode, local, remote, mib, expected, interrupt):
    dest = remote + "/" + mode + "-resume.bin"
    stage = dest + ".sendnear-partial"
    port = free_port(mode)
    host_args = [str(EXE), "peer", "resume", "serve", mode, f"127.0.0.1:{port}",
                 str(local / "keys"), str(mib), str(local / "source.bin"), "-", "-"]
    client_args = [str(ADB), "-s", SERIAL, "shell", remote + "/bench", "peer", "resume",
                   "connect", mode, f"10.0.2.2:{port}", remote, str(mib), "-", dest, expected]
    label = mode + ("-cut" if interrupt else "-restart")
    hp = local / (label + "-host.log")
    cp = local / (label + "-android.log")
    with hp.open("w") as h, cp.open("w") as c:
        host = subprocess.Popen(host_args, stdout=h, stderr=subprocess.STDOUT)
        client = None
        try:
            deadline = time.monotonic() + 20
            while "READY " not in hp.read_text(errors="replace"):
                if host.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("Server not ready")
                time.sleep(.05)
            client = subprocess.Popen(client_args, stdout=c, stderr=subprocess.STDOUT)
            if interrupt:
                deadline = time.monotonic() + 45
                observed = False
                while time.monotonic() < deadline and host.poll() is None and client.poll() is None:
                    p = subprocess.run([str(ADB), "-s", SERIAL, "shell", "stat", "-c", "%s", stage],
                                       capture_output=True, text=True, timeout=5)
                    if p.returncode == 0 and p.stdout.strip().isdigit() and 3 * CHUNK <= int(p.stdout.strip()) < mib * CHUNK:
                        observed = True
                        break
                    time.sleep(.1)
                if not observed:
                    raise RuntimeError("No valid partial checkpoint observed")
                stop(host)
                status = client.wait(timeout=90 if mode == "quic" else 20)
                if status == 0 or "PASS client" in cp.read_text(errors="replace"):
                    raise RuntimeError("Interrupted transfer succeeded unexpectedly")
                adb("shell", "test", "!", "-e", dest)
                retained = int(adb("shell", "stat", "-c", "%s", stage))
                if not 3 * CHUNK <= retained < mib * CHUNK:
                    raise RuntimeError("Unexpected checkpoint length")
                print(f"CUT {mode}: retained={retained} bytes; no destination; client={status}", flush=True)
                return retained // CHUNK * CHUNK
            cs = client.wait(timeout=140)
            hs = host.wait(timeout=20)
            host_log = hp.read_text(errors="replace")
            client_log = cp.read_text(errors="replace")
            if cs or hs or "PASS server" not in host_log or "PASS client" not in client_log:
                raise RuntimeError(f"Resume failed: {hs}/{cs}")
            a = re.search(r"RESUME_SEND offset=(\d+) remaining=(\d+)", host_log)
            b = re.search(r"RESUME_RECEIVE offset=(\d+) remaining=(\d+)", client_log)
            if not a or not b or a.groups() != b.groups():
                raise RuntimeError("Resume offsets did not agree")
            offset, remaining = map(int, a.groups())
            if remaining != mib * CHUNK - offset:
                raise RuntimeError("Remaining length mismatch")
            adb("shell", "test", "!", "-e", stage)
            if remote_sha(dest) != sha(local / "source.bin"):
                raise RuntimeError("Independent SHA-256 mismatch")
            print(f"RESUMED {mode}: offset={offset}, remaining={remaining}; SHA-256 verified; both exit 0", flush=True)
            return offset
        except Exception:
            print("Host:", hp.read_text(errors="replace"), flush=True)
            print("Android:", cp.read_text(errors="replace"), flush=True)
            raise
        finally:
            stop(host)
            stop(client)

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--mode", choices=("tcp", "quic", "both"), default="both")
    p.add_argument("--mib", type=int, default=32)
    args = p.parse_args()
    if not 16 <= args.mib <= 128:
        p.error("16..128 MiB only")
    if adb("emu", "avd", "name").splitlines()[0] != "SendNear_API33" or adb("shell", "getprop", "sys.boot_completed") != "1":
        raise RuntimeError("Dedicated booted emulator required")
    remote = "/data/local/tmp/sendnear-resume-" + uuid.uuid4().hex
    with tempfile.TemporaryDirectory(prefix="resume-peer-", dir=ROOT) as tmp:
        local = Path(tmp)
        try:
            adb("shell", "mkdir", "-m", "700", remote)
            run(EXE, "peer", "init", local / "keys")
            adb("push", NATIVE, remote + "/bench")
            adb("shell", "chmod", "700", remote + "/bench")
            for name in ("client.der", "client.key", "server.der"):
                adb("push", local / "keys" / name, remote + "/" + name)
            adb("shell", "chmod", "600", remote + "/client.key")
            expected = digest(run(EXE, "peer", "fixture", local / "source.bin", args.mib, "resume-fixture"))
            for mode in ("tcp", "quic") if args.mode == "both" else (args.mode,):
                retained = session(mode, local, remote, args.mib, expected, True)
                resumed = session(mode, local, remote, args.mib, expected, False)
                if resumed != retained or resumed == 0:
                    raise RuntimeError("Did not reuse retained prefix")
            print("PASS: interrupted processes restarted and retained data reused", flush=True)
        finally:
            adb("shell", "rm", "-rf", remote)

if __name__ == "__main__":
    main()
