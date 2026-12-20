#!/usr/bin/env python3
"""Exercise the NTFS resize helper against a disposable file via its wire protocol."""
import argparse
import hashlib
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile


def serve(binary, image, target, socket_path):
    size = image.stat().st_size
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.bind(str(socket_path))
        sock.listen()
        sock.settimeout(10)
        child = subprocess.Popen([binary, str(socket_path), str(target)])
        reads = writes = 0
        try:
            conn, _ = sock.accept()
            conn.settimeout(10)
            with conn, conn.makefile("rb") as wire, image.open("r+b") as disk:
                while header := wire.read(16):
                    op, count, offset = struct.unpack("<IIQ", header)
                    assert count <= 65536 and offset + count <= size
                    if op == 1:
                        disk.seek(offset)
                        data = disk.read(count)
                        assert len(data) == count
                        conn.sendall(struct.pack("<IQ", 0, count) + data)
                        reads += 1
                    elif op == 2:
                        data = wire.read(count)
                        assert len(data) == count
                        disk.seek(offset)
                        assert disk.write(data) == count
                        conn.sendall(struct.pack("<IQ", 0, count))
                        writes += 1
                    elif op == 3:
                        conn.sendall(struct.pack("<IQ", 0, size))
                    elif op == 4:
                        disk.flush()
                        conn.sendall(struct.pack("<IQ", 0, 0))
                    else:
                        raise AssertionError(op)
            return child.wait(timeout=10), reads, writes
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        image = root / "volume"
        image.touch()
        size = 128 * 1024 * 1024
        target = 96 * 1024 * 1024
        os.truncate(image, size)
        subprocess.run(["mkntfs", "-F", "-Q", image], check=True)
        payload = root / "original"
        payload.write_bytes(b"Useful data example\0" * 1734)
        subprocess.run(["ntfscp", "-f", image, payload, "/keep.txt"], check=True)

        status, reads, writes = serve(binary, image, 512, root / "too-small")
        assert status == 3 and reads and not writes
        status, reads, writes = serve(binary, image, target, root / "shrink")
        assert status == 0 and reads and writes
        os.truncate(image, target)
        with image.open("rb") as disk:
            primary = disk.read(512)
            disk.seek(target - 512)
            assert primary == disk.read(512)
            assert struct.unpack_from("<Q", primary, 40)[0] < target // 512
        subprocess.run(["ntfsresize", "-i", "-f", image], check=True)
        # Upstream schedules a Windows consistency check, hence the force
        # option on these independent read-only host verification tools.
        assert subprocess.check_output(["ntfscat", "-f", image, "/keep.txt"]) == payload.read_bytes()

        before = digest(image)
        status, reads, writes = serve(binary, image, 64 * 1024 * 1024, root / "dirty")
        assert status == 2 and reads and not writes and digest(image) == before
        hibernated = root / "hibernated"
        with hibernated.open("wb") as disk:
            disk.truncate(32 * 1024 * 1024)
        subprocess.run(["mkntfs", "-F", "-Q", hibernated], check=True)
        marker = root / "header"
        marker.write_bytes(b"HIBR" + bytes(4092))
        subprocess.run(["ntfscp", hibernated, marker, "/hiberfil.sys"], check=True)
        before = digest(hibernated)
        status, reads, writes = serve(binary, hibernated, 16 * 1024 * 1024, root / "hibernate-socket")
        assert status == 2 and reads and not writes and digest(hibernated) == before
        print("NTFS helper: file preservation, size, dirty and hibernation checks passed.")


if __name__ == "__main__":
    main()
