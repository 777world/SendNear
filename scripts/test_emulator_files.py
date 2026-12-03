"""SendNear disk-to-disk socket test, isolated to the dedicated Android emulator."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "experiments/transfer-bench/target/release/sendnear-transfer-bench.exe"
NATIVE = ROOT / "tooling/android-target/x86_64-linux-android/release/sendnear-transfer-bench"
ADB = Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk/platform-tools/adb.exe"
SERIAL = "emulator-5560"

def run(*args, timeout=180):
    result = subprocess.run([str(a) for a in args], capture_output=True, text=True,
                            timeout=timeout, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"Command exit {result.returncode}: {result.stdout.strip()} {result.stderr.strip()}")
    return result.stdout.strip()

def adb(*args, timeout=180):
    return run(ADB, "-s", SERIAL, *args, timeout=timeout)

def digest(output):
    match = re.fullmatch(r"FIXTURE ([0-9a-f]{64})", output.strip())
    if not match:
        raise RuntimeError("Invalid fixture digest output")
    return match[1]

def sha(path):
    with open(path, "rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()

def remote_sha(path):
    return adb("shell", "sha256sum", path).split()[0]

def free_port(mode):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM if mode == "tcp" else socket.SOCK_DGRAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]

def trial(mode, direction, mib, local, remote, win_hash, android_hash, win_sha, android_sha):
    port = free_port(mode)
    host_send = direction in ("download", "duplex")
    host_recv = direction in ("upload", "duplex")
    host_dest = local / f"{mode}-{direction}-received.bin"
    remote_dest = f"{remote}/{mode}-{direction}-received.bin"
    command = [str(EXE), "peer", "file", "serve", mode, f"127.0.0.1:{port}",
               str(local / "keys"), str(mib),
               str(local / "windows.bin") if host_send else "-",
               str(host_dest) if host_recv else "-", android_hash if host_recv else "-"]
    log = local / f"{mode}-{direction}.log"
    with log.open("w", encoding="utf-8") as handle:
        proc = subprocess.Popen(command, stdout=handle, stderr=subprocess.STDOUT, text=True)
        try:
            deadline = time.monotonic() + 20
            while "READY " not in log.read_text(encoding="utf-8", errors="replace"):
                if proc.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("Host not ready: " + log.read_text(errors="replace"))
                time.sleep(.05)
            result = adb("shell", f"{remote}/bench", "peer", "file", "connect", mode,
                         f"10.0.2.2:{port}", remote, str(mib),
                         f"{remote}/android.bin" if host_recv else "-",
                         remote_dest if host_send else "-", win_hash if host_send else "-",
                         timeout=150)
            status = proc.wait(timeout=20)
            host = log.read_text(encoding="utf-8", errors="replace")
            if status != 0 or "PASS server" not in host or "PASS client" not in result:
                raise RuntimeError(f"Transfer failed: {host} {result}")
            if host_recv:
                if host_dest.stat().st_size != mib * 1048576 or sha(host_dest) != android_sha:
                    raise RuntimeError("Windows destination SHA-256/length mismatch")
                if Path(str(host_dest) + ".sendnear-partial").exists():
                    raise RuntimeError("Windows staging file remains")
            if host_send:
                if remote_sha(remote_dest) != win_sha:
                    raise RuntimeError("Android destination SHA-256 mismatch")
                if adb("shell", "test", "!", "-e", remote_dest + ".sendnear-partial") != "":
                    raise RuntimeError("Unexpected Android staging test output")
            print(f"PASS {mode} {direction} {mib} MiB/direction; independent SHA-256 verified", flush=True)
            print(result, flush=True)
            print(host.strip(), flush=True)
        except Exception:
            print("Host diagnostic:", log.read_text(encoding="utf-8", errors="replace"), flush=True)
            raise
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)

def interruption(mib, local, remote, win_hash):
    """Terminate only our sending process while a real Android file is staged."""
    port = free_port("tcp")
    dest = remote + "/interrupted.bin"
    stage = dest + ".sendnear-partial"
    command = [str(EXE), "peer", "file", "serve", "tcp", f"127.0.0.1:{port}",
               str(local / "keys"), str(mib), str(local / "windows.bin"), "-", "-"]
    host_log = local / "interrupted-host.log"
    client_log = local / "interrupted-client.log"
    with host_log.open("w", encoding="utf-8") as out, client_log.open("w", encoding="utf-8") as client_out:
        host = subprocess.Popen(command, stdout=out, stderr=subprocess.STDOUT)
        client = None
        try:
            deadline = time.monotonic() + 20
            while "READY " not in host_log.read_text(errors="replace"):
                if host.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("Interruption host not ready")
                time.sleep(.05)
            client = subprocess.Popen([str(ADB), "-s", SERIAL, "shell", remote + "/bench",
                                       "peer", "file", "connect", "tcp", f"10.0.2.2:{port}",
                                       remote, str(mib), "-", dest, win_hash],
                                      stdout=client_out, stderr=subprocess.STDOUT)
            deadline = time.monotonic() + 25
            partial_size = None
            while time.monotonic() < deadline and host.poll() is None and client.poll() is None:
                stat = subprocess.run([str(ADB), "-s", SERIAL, "shell", "stat", "-c", "%s", stage],
                                      capture_output=True, text=True, timeout=5)
                if stat.returncode == 0 and stat.stdout.strip().isdigit():
                    size = int(stat.stdout.strip())
                    if 0 < size < mib * 1048576:
                        partial_size = size
                        break
                time.sleep(.1)
            if partial_size is None:
                raise RuntimeError("Failed to observe a partially written file")
            host.kill()
            host.wait(timeout=10)
            status = client.wait(timeout=20)
            log = client_log.read_text(errors="replace")
            if status == 0 or "PASS client" in log:
                raise RuntimeError("Interrupted transfer was reported successful")
            adb("shell", "test", "!", "-e", dest)
            final_partial = int(adb("shell", "stat", "-c", "%s", stage))
            if not 0 < final_partial < mib * 1048576:
                raise RuntimeError("Interrupted staging size unexpected")
            print(f"PASS interrupted TCP download: {final_partial}/{mib * 1048576} staged bytes; no final file; client exit {status}", flush=True)
            print(log.strip(), flush=True)
        finally:
            if host.poll() is None:
                host.kill()
                host.wait(timeout=10)
            if client is not None and client.poll() is None:
                client.kill()
                client.wait(timeout=10)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mib", type=int, default=16)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--duplex-only", action="store_true")
    modes.add_argument("--interrupt-only", action="store_true")
    args = parser.parse_args()
    if not 1 <= args.mib <= 256:
        parser.error("test harness accepts 1..256 MiB")
    if adb("emu", "avd", "name").splitlines()[0] != "SendNear_API33":
        raise RuntimeError("Refusing to modify a different emulator")
    if adb("shell", "getprop", "sys.boot_completed") != "1":
        raise RuntimeError("Emulator is not fully booted")
    remote = "/data/local/tmp/sendnear-files-" + uuid.uuid4().hex
    with tempfile.TemporaryDirectory(prefix="file-peer-", dir=ROOT) as temp:
        local = Path(temp)
        try:
            adb("shell", "mkdir", "-m", "700", remote)
            run(EXE, "peer", "init", local / "keys")
            adb("push", NATIVE, remote + "/bench")
            adb("shell", "chmod", "700", remote + "/bench")
            for name in ("client.der", "client.key", "server.der"):
                adb("push", local / "keys" / name, remote + "/" + name)
            adb("shell", "chmod", "600", remote + "/client.key")
            win_hash = digest(run(EXE, "peer", "fixture", local / "windows.bin", args.mib, "windows"))
            android_hash = digest(adb("shell", remote + "/bench", "peer", "fixture",
                                      remote + "/android.bin", str(args.mib), "android"))
            if win_hash == android_hash:
                raise RuntimeError("Fixtures must be distinct")
            win_sha = sha(local / "windows.bin")
            android_sha = remote_sha(remote + "/android.bin")
            if args.interrupt_only:
                interruption(args.mib, local, remote, win_hash)
            else:
                directions = ("duplex",) if args.duplex_only else ("upload", "download", "duplex")
                for mode in ("tcp", "quic"):
                    for direction in directions:
                        trial(mode, direction, args.mib, local, remote, win_hash, android_hash, win_sha, android_sha)
            print("PASS: all requested cross-device file trials", flush=True)
        finally:
            adb("shell", "rm", "-rf", remote)

if __name__ == "__main__":
    main()
