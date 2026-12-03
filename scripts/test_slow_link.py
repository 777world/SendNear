"""PC-only, transparent TCP byte-rate proxy. No global network settings or TLS termination."""
import asyncio
import argparse
import hashlib
from pathlib import Path
import re
import socket
import sqlite3
from contextlib import closing
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "experiments/transfer-bench/target/release/sendnear-transfer-bench.exe"
MIB = 1048576

def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]

def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

class Relay:
    def __init__(self, target, rate):
        self.target = target
        self.rate = rate
        self.tasks = set()

    async def pump(self, reader, writer):
        # Pace ciphertext, not application data. Each direction has its own cap.
        while data := await reader.read(16384):
            await asyncio.sleep(len(data) / self.rate)
            writer.write(data)
            await writer.drain()
        if writer.can_write_eof():
            writer.write_eof()

    async def connection(self, reader, writer):
        task = asyncio.current_task()
        self.tasks.add(task)
        upstream = None
        try:
            source, upstream = await asyncio.open_connection("127.0.0.1", self.target)
            async with asyncio.TaskGroup() as group:
                group.create_task(self.pump(reader, upstream))
                group.create_task(self.pump(source, writer))
        except (OSError, ExceptionGroup):
            pass
        finally:
            for w in (writer, upstream):
                if w is not None:
                    w.close()
            self.tasks.discard(task)

    async def start(self):
        self.server = await asyncio.start_server(self.connection, "127.0.0.1", 0)
        return self.server.sockets[0].getsockname()[1]

    async def close(self):
        self.server.close()
        tasks = list(self.tasks)
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        await self.server.wait_closed()

async def session(local, dest, size, expected, rate, cut):
    target = free_port()
    relay = Relay(target, rate)
    port = await relay.start()
    host = client = None
    stage = Path(str(dest) + ".sendnear-partial")
    try:
        host = await asyncio.create_subprocess_exec(str(EXE), "peer", "journal", "serve", "tcp",
                  f"127.0.0.1:{target}", str(local / "keys"), str(size), str(local / "source.bin"), "-", "-",
                  stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.STDOUT)
        ready = (await asyncio.wait_for(host.stdout.readline(), 10)).decode()
        if "READY " not in ready:
            raise RuntimeError("Listener did not start: " + ready)
        start = time.monotonic()
        client = await asyncio.create_subprocess_exec(str(EXE), "peer", "journal", "connect", "tcp",
                  f"127.0.0.1:{port}", str(local / "keys"), str(size), "-", str(dest), expected,
                  stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.STDOUT)
        if cut:
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                if stage.exists() and 2*MIB <= stage.stat().st_size < size*MIB:
                    break
                if client.returncode is not None:
                    raise RuntimeError("Receiver exited before interruption")
                await asyncio.sleep(.05)
            else:
                raise RuntimeError("No checkpoint reached")
            await relay.close()
        c, h = await asyncio.wait_for(asyncio.gather(client.communicate(), host.communicate()), 40)
        logs = c[0].decode() + h[0].decode()
        if cut:
            if not client.returncode or not host.returncode or dest.exists():
                raise RuntimeError("Interruption reported false success: " + logs)
            db = Path(str(dest) + ".sendnear-journal.sqlite3")
            with closing(sqlite3.connect(db)) as conn:
                retained = conn.execute("SELECT offset FROM checkpoint WHERE id=1").fetchone()[0]
            if retained > stage.stat().st_size or retained % MIB:
                raise RuntimeError("Invalid durable checkpoint")
            # Simulate bytes written after the most recent durable DB commit.
            with stage.open("ab") as f:
                f.write(b"uncommitted-tail" * 19)
            print(f"CUT: journal retained {retained} bytes; appended uncommitted tail; no published file", flush=True)
            return retained
        if client.returncode or host.returncode:
            raise RuntimeError(logs)
        a = re.search(r"RESUME_SEND offset=(\d+) remaining=(\d+)", logs)
        if not a or sha(dest) != sha(local / "source.bin") or stage.exists():
            raise RuntimeError("Independent verification failed: " + logs)
        offset, remaining = map(int, a.groups())
        with closing(sqlite3.connect(Path(str(dest) + ".sendnear-journal.sqlite3"))) as conn:
            committed = conn.execute("SELECT offset FROM checkpoint WHERE id=1").fetchone()[0]
        if committed != size*MIB:
            raise RuntimeError("Final journal incomplete")
        print(f"PASS rate_cap={rate/MIB:.2f} MiB/s offset={offset} sent={remaining} elapsed={time.monotonic()-start:.2f}s SHA256 match", flush=True)
        return offset
    finally:
        await relay.close()
        for proc in (client, host):
            if proc is not None and proc.returncode is None:
                proc.kill()
                await proc.wait()

async def main():
    with tempfile.TemporaryDirectory(prefix="slow-link-", dir=ROOT) as tmp:
        local = Path(tmp)
        subprocess.run([str(EXE), "peer", "init", str(local/"keys")], check=True, capture_output=True)
        output = subprocess.check_output([str(EXE), "peer", "fixture", str(local/"source.bin"), "8", "slow-link"], text=True)
        expected = re.fullmatch(r"FIXTURE ([0-9a-f]{64})", output.strip())[1]
        if await session(local, local/"slow.bin", 8, expected, MIB//2, False) != 0:
            raise RuntimeError("Fresh transfer used stale offset")
        dest = local/"recovered.bin"
        retained = await session(local, dest, 8, expected, MIB, True)
        if retained < 2*MIB:
            raise RuntimeError("No useful checkpoint")
        if await session(local, dest, 8, expected, MIB//2, False) != retained:
            raise RuntimeError("Recovery did not reuse retained prefix")
        print("PASS slow-link and disconnect recovery; PC-only synthetic link", flush=True)

if __name__ == "__main__":
    asyncio.run(main())
