"""Cross-check F-Droid game snapshots against signed APKs.

Run test_fdroid.sh ENTRY INDEX PACKAGE APK to verify the signer and manifest
before auditing a release here. Do not copy any game files into the tree.
"""
import argparse
import hashlib
from pathlib import Path
import re
import struct
import zipfile


ROOT = Path(__file__).resolve().parents[2]
KERNEL = ROOT / "kernel/src/syscall/linux/android/package/x86_64"
PACKAGES = {
    "de.sesu8642.feudaltactics": (4, "29936ee82d344022fb11d2317aba54e8b9ea1a88987c45c882165664abcb9d9e"),
    "com.shatteredpixel.shatteredpixeldungeon": (5, "15b20936887ecd3f3a1895cc890da9e73180ffd6c1dc726d7f9f8aef658f5cbd"),
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def check(package, apk):
    slot, pin = PACKAGES[package]
    data = apk.read_bytes()
    if sha(data) != pin:
        raise ValueError(f"{package} does not match the reviewed release")
    store = (ROOT / "bin/axe/src/store_game.rs").read_text()
    kernel = (KERNEL / "package.rs").read_text()
    assert package in store and pin in store
    assert sha(package.encode()) + ".apk" in kernel
    step = 1 << 20
    pins = [sha(data[i:i + step]) for i in range(0, len(data), step)]
    assert (KERNEL / f"slot{slot}.sha256").read_text().splitlines() == pins
    with zipfile.ZipFile(apk) as archive:
        for lib, suffix in (("GDX", ""), ("FREETYPE", "-freetype")):
            name = f"lib/x86_64/libgdx{suffix}.so"
            entries = [e for e in archive.infolist() if e.filename == name]
            assert len(entries) == 1
            elf = archive.read(entries[0])
            assert elf[:6] == b"\x7fELF\x02\x01"
            assert struct.unpack_from("<HH", elf, 16) == (3, 62)
            ph, = struct.unpack_from("<Q", elf, 32)
            stride, count = struct.unpack_from("<HH", elf, 54)
            ranges = []
            for n in range(count):
                fields = struct.unpack_from("<IIQQQQQQ", elf, ph + n * stride)
                typ, flags, offset, addr, _, size, mem, align = fields
                if typ == 1 and flags & 1:
                    assert flags == 5 and size == mem and offset + size <= len(elf)
                    assert align >= 4096 and offset % 4096 == addr % 4096
                    ranges.append((offset, size))
            spec = kernel.split(f"static {lib}{slot}: Spec = Spec {{", 1)[1].split("};", 1)[0]
            assert f'AXEStore{slot}{suffix}.so' in spec and name in store
            assert sha(elf) in store and sha(elf) in spec
            assert f"size: {len(elf):_}," in spec
            expected = re.findall(r"\((\d+), (0x[0-9a-f]+)\)", spec)
            assert ranges and ranges == [(int(o), int(s, 16)) for o, s in expected]
    print(f"PASS {package}: {len(pins)} verified chunks and two signed native libraries")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", choices=PACKAGES)
    parser.add_argument("apk", type=Path)
    args = parser.parse_args()
    check(args.package, args.apk)
