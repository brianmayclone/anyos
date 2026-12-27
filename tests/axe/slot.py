"""Check the signed 2FAS profile against the kernel's immutable APK snapshot policy.

Run test_fdroid.sh --upstream APK first to verify the signer and manifest.
Only the pinned release can be used to check or regenerate the SHA-256 list.
"""
import argparse
import hashlib
from pathlib import Path
import struct
import zipfile
import io


APK_SHA256 = "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739"
KERNEL = Path(__file__).resolve().parents[2] / "kernel/src/syscall/linux/android/package/x86_64"


def check(apk, update=False):
    data = apk.read_bytes()
    assert len(data) == 61_500_372 and hashlib.sha256(data).hexdigest() == APK_SHA256
    ranges = []
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for entry in archive.infolist():
            if entry.filename not in {
                "lib/x86_64/libandroidx.graphics.path.so",
                "lib/x86_64/libdatastore_shared_counter.so",
                "lib/x86_64/libsqlcipher.so",
            }:
                continue
            assert entry.compress_type == zipfile.ZIP_STORED
            name, extra = struct.unpack_from("<HH", data, entry.header_offset + 26)
            start = entry.header_offset + 30 + name + extra
            elf = archive.read(entry)
            assert data[start:start + len(elf)] == elf and start % 4096 == 0
            assert elf[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<HH", elf, 16) == (3, 62)
            ph = struct.unpack_from("<Q", elf, 32)[0]
            stride, count = struct.unpack_from("<HH", elf, 54)
            for i in range(count):
                typ, flags, off, addr, _, size, mem, align = struct.unpack_from("<IIQQQQQQ", elf, ph + i * stride)
                if typ == 1 and flags & 1:
                    assert flags == 5 and size == mem and off + size <= len(elf)
                    assert align >= 4096 and off % 4096 == addr % 4096
                    print(entry.filename, start + off - off % 4096, hex(off % 4096 + size))
                    ranges.append((start + off - off % 4096, off % 4096 + size))
    assert sorted(ranges) == [(31375360, 0x1ec0), (37306368, 0x1280), (37388288, 0x216b20)]
    step = 1 << 20
    expected = "".join(hashlib.sha256(data[i:i+step]).hexdigest() + "\n" for i in range(0, len(data), step))
    path = KERNEL / "slot2.sha256"
    if update:
        path.write_text(expected)
    assert path.read_text() == expected
    print("PASS signed release digest, 59 snapshot pins and three executable x86_64 segments")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    parser.add_argument("--update", action="store_true")
    args = parser.parse_args()
    check(args.apk, args.update)
