"""Private SATA scratch backend. Hold one overwrite before applying or replying.

The Unix socket speaks old-style NBD to QEMU only. No kernel NBD device.
"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import mmap
import os
from pathlib import Path
import socket
import struct
import tempfile
from threading import Event

from run import check


def serve(listener, scratch, replacement, old, held, release):
    with listener.accept()[0] as client, scratch.open("r+b", buffering=0) as disk:
        size = os.fstat(disk.fileno()).st_size
        client.settimeout(120)
        client.sendall(struct.pack(">8sQQI124x", b"NBDMAGIC", 0x420281861253, size, 5))
        flushes = 0
        flushed_at = None
        with client.makefile("rb") as stream:
            while True:
                request = stream.read(28)
                check(len(request) == 28, "stopped before overwrite")
                magic, cmd, token, pos, length = struct.unpack(">IIQQI", request)
                check(magic == 0x25609513 and pos + length <= size, "bad disk request")
                disk.seek(pos)
                data = b""
                if cmd == 0:
                    data = disk.read(length)
                    check(len(data) == length, "short scratch read")
                elif cmd == 1:
                    block = stream.read(length)
                    check(len(block) == length, "short scratch write")
                    if block.startswith(replacement[:512]):
                        check(length >= len(replacement) and block.startswith(replacement),
                              "incomplete overwrite")
                        check(disk.read(len(replacement)) == old[:len(replacement)], "wrong old data")
                        check(flushed_at == pos, "no flush covering original pattern")
                        print("Holding write before reply", pos, length, "prior flushes", flushes, flush=True)
                        held.set()
                        check(release.wait(30), "VM not stopped")
                        return
                    if flushed_at is not None and pos < flushed_at + len(old) and pos + length > flushed_at:
                        flushed_at = None
                    check(disk.write(block) == length, "short backing write")
                elif cmd == 3 and length == 0:
                    os.fsync(disk.fileno())
                    flushes += 1
                    # This fixture uses a single contiguous file. Require its
                    # complete contents at the later overwrite offset, not
                    # merely a flush during formatting or mount.
                    with mmap.mmap(disk.fileno(), 0, access=mmap.ACCESS_READ) as image:
                        start = image.find(old)
                    flushed_at = start if start >= 0 else None
                    if flushed_at is not None:
                        print("Flush with original pattern", flushes, flushed_at, len(old), flush=True)
                else:
                    raise RuntimeError(f"unexpected scratch command {cmd}")
                client.sendall(struct.pack(">IIQ", 0x67446698, 0, token) + data)


@contextmanager
def hold_write(args, scratch, replacement, old):
    with tempfile.TemporaryDirectory() as work, socket.socket(socket.AF_UNIX) as listener:
        path = str(Path(work) / "sata")
        listener.bind(path)
        listener.listen(1)
        listener.settimeout(20)

        def attach(cmd):
            cmd = cmd.copy()
            index = cmd.index(f"if=none,id=extra,format=raw,file={scratch}")
            cmd[index] = f"if=none,id=extra,format=raw,file=nbd:unix:{path}"
            return cmd

        release = Event()
        held = Event()
        with ThreadPoolExecutor(1) as pool:
            task = pool.submit(serve, listener, scratch, replacement, old, held, release)
            args.adjust_qemu = attach
            try:
                yield held
            finally:
                del args.adjust_qemu
                release.set()
                task.result(timeout=30)
