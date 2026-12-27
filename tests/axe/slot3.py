"""Audit the immutable data slot and native code range for F-Droid Unciv 5.0.6.

First run test_fdroid.sh with com.unciv.app and the signed APK.
This test accepts no other release, including in --update mode.
"""
import argparse
import hashlib
import io
from pathlib import Path
import struct
import zipfile


APK_SHA256 = "fa1b429b5ac3c9698e32c3ab284670aab6ad5ded01e52d047a7fe05ebe1ba71f"
LIB_SHA256 = "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca"
KERNEL = Path(__file__).resolve().parents[2] / "kernel/src/syscall/linux/android/package/x86_64"


def check(apk, update=False):
    data = apk.read_bytes()
    if len(data) != 27_662_625 or hashlib.sha256(data).hexdigest() != APK_SHA256:
        raise ValueError("expected F-Droid Unciv 5.0.6 (1291)")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = [e for e in archive.infolist() if e.filename == "lib/x86_64/libgdx.so"]
        assert len(entries) == 1 and entries[0].compress_type == zipfile.ZIP_DEFLATED
        elf = archive.read(entries[0])
    assert len(elf) == 193_008 and hashlib.sha256(elf).hexdigest() == LIB_SHA256
    assert elf[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<HH", elf, 16) == (3, 62)
    ph, = struct.unpack_from("<Q", elf, 32)
    stride, count = struct.unpack_from("<HH", elf, 54)
    ranges = []
    for i in range(count):
        typ, flags, off, addr, _, size, mem, align = struct.unpack_from("<IIQQQQQQ", elf, ph + i * stride)
        if typ == 1 and flags & 1:
            assert flags == 5 and size == mem and off + size <= len(elf)
            assert align >= 4096 and off % 4096 == addr % 4096
            ranges.append((off, size))
    assert ranges == [(0, 0x2e6d0)]
    source = (KERNEL / "package.rs").read_text()
    assert LIB_SHA256 in source and "code: &[(0, 0x2e6d0)]" in source
    assert hashlib.sha256(b"com.unciv.app").hexdigest() + ".apk" in source
    step = 1 << 20
    expected = "".join(hashlib.sha256(data[i:i+step]).hexdigest() + "\n" for i in range(0, len(data), step))
    path = KERNEL / "slot3.sha256"
    if update:
        path.write_text(expected)
    assert path.read_text() == expected
    print("PASS release digest, 27 APK chunks, deflated library, one executable x86_64 segment")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    parser.add_argument("--update", action="store_true")
    args = parser.parse_args()
    check(args.apk, args.update)
