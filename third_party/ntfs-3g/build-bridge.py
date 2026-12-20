#!/usr/bin/env python3
"""Build the statically linked, planner-only NTFS resize utility."""
import hashlib
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ARCHIVES = {
    "ntfs-3g_2022.10.3.orig.tar.gz": "8bd7749ea9d8534c9f0664d48b576e90b96d45ec8803c9427f6ffaa2f0dde299",
    "ntfs-3g_2022.10.3-1+deb12u3.debian.tar.xz": "458cbea82c6201583ac5eb692a0a3e06af3dfa0671caa385a26535f2dadf946b",
}


def main():
    output = Path(sys.argv[1]).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        for file, expected in ARCHIVES.items():
            path = HERE / file
            if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
                raise ValueError("Invalid source archive: " + file)
            subprocess.run(["tar", "xf", path, "-C", work], check=True)
        source = work / "ntfs-3g-2022.10.3"
        for name in (work / "debian/patches/series").read_text().splitlines():
            subprocess.run(["patch", "-p1", "-i", work / "debian/patches" / name],
                           cwd=source, check=True)

        subprocess.run(["patch", "-p1", "-i", HERE / "planner.patch"],
                       cwd=source, check=True)
        shutil.copyfile(HERE / "bridge.c", source / "libntfs-3g/unix_io.c")
        env = dict(os.environ, CC=os.environ.get("NTFS_LINUX_CC", "gcc"),
                   CFLAGS="-O2 -g0 -m64", LDFLAGS="-m64", LC_ALL="C")
        subprocess.run(["./autogen.sh"], cwd=source, env=env, check=True)
        subprocess.run(["./configure", "--host=x86_64-linux-gnu", "--disable-ntfs-3g", "--disable-crypto",
                        "--disable-shared", "--enable-really-static", "--disable-mtab",
                        "--disable-nfconv"], cwd=source, env=env, check=True)
        subprocess.run(["make", "-j2", "-C", "libntfs-3g"], cwd=source, env=env, check=True)
        subprocess.run(["make", "-j2", "-C", "ntfsprogs", "ntfsresize",
                        "ntfsresize_LDFLAGS=-all-static"],
                       cwd=source, env=env, check=True)
        binary = source / "ntfsprogs/ntfsresize"
        elf = binary.read_bytes()
        if elf[:6] != b"\x7fELF\x02\x01" or struct.unpack_from("<H", elf, 18)[0] != 62:
            raise ValueError("Expected x86-64 Linux ELF")
        phoff = struct.unpack_from("<Q", elf, 32)[0]
        entsize, count = struct.unpack_from("<HH", elf, 54)
        if any(struct.unpack_from("<I", elf, phoff + i * entsize)[0] in (2, 3)
               for i in range(count)):
            raise ValueError("Expected entirely static ELF with no interpreter")
        shutil.copyfile(binary, output)
        output.chmod(0o755)
        subprocess.run([os.environ.get("NTFS_LINUX_STRIP", "strip"), output], check=True)


if __name__ == "__main__":
    main()
