"""Print candidate AXE Spec fields for an independently verified release.

Supply the trusted SHA-256 of the entire local .apk or .so. Verify APK signing
and provenance separately. This tool neither signs nor installs a package.
Compressed libraries need separate .so pins. Other ABIs contribute no code.
"""
import argparse
import hashlib
import io
from pathlib import Path
import re
import struct
import zipfile


CHUNK = 1 << 20
PAGE = 4096
PHDR = struct.Struct("<IIQQQQQQ")
ARM = "lib/arm64-v8a/"


def elf_code(data, base=0):
    """Match the RX mapping from the page containing p_offset to the file end of PT_LOAD."""
    if (len(data) < 64 or data[:7] != b"\x7fELF\x02\x01\x01"
            or struct.unpack_from("<HHI", data, 16) != (3, 183, 1)):
        raise ValueError("expected little-endian ELF64 AArch64 ET_DYN")
    table, = struct.unpack_from("<Q", data, 32)
    header, stride, count = struct.unpack_from("<HHH", data, 52)
    if (header != 64 or table < header or stride != PHDR.size or not 0 < count < 0xffff
            or table + count * stride > len(data)):
        raise ValueError("invalid ELF program header table")
    code = []
    previous = 0
    for i in range(count):
        kind, flags, off, addr, _, size, mem, align = PHDR.unpack_from(data, table + i * stride)
        if kind == 3:
            raise ValueError("unexpected PT_INTERP in shared library")
        if kind != 1:
            continue
        if (size > mem or off + size > len(data) or addr + mem > 1 << 64
                or addr < previous or align < PAGE or align & (align - 1)
                or off % align != addr % align):
            raise ValueError("invalid PT_LOAD extent or alignment")
        previous = (addr + mem + PAGE - 1) // PAGE * PAGE
        if flags & 1:
            if flags != 5 or not size or size != mem:
                raise ValueError("expected file-backed RX PT_LOAD")
            prefix = off % PAGE
            code.append((base + off - prefix, size + prefix))
    if not code:
        raise ValueError("missing executable PT_LOAD")
    return code


def apk_code(data):
    code = []
    seen = set()
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for entry in archive.infolist():
            name = entry.orig_filename
            if not name.startswith(ARM) or not name.endswith(".so"):
                continue
            if (not re.fullmatch(r"lib/arm64-v8a/lib[A-Za-z0-9._-]+\.so", name)
                    or len(name) > 256 or name in seen):
                raise ValueError("invalid or duplicate ARM64 library path")
            seen.add(name)
            if entry.compress_type != zipfile.ZIP_STORED:
                continue
            pos = entry.header_offset
            if pos < 0 or pos + 30 > len(data) or data[pos:pos+4] != b"PK\x03\x04":
                raise ValueError("invalid local ZIP header")
            flags, method, _, _, crc, packed, size, n, extra = struct.unpack_from(
                "<HHHHIIIHH", data, pos + 6)
            start = pos + 30 + n + extra
            if (flags != entry.flag_bits or flags & 9 or method != 0
                    or data[pos+30:pos+30+n] != name.encode() or crc != entry.CRC
                    or not packed == size == entry.file_size == entry.compress_size
                    or start % PAGE or start + size > len(data)):
                raise ValueError(f"invalid or unaligned stored member: {name}")
            # ZipFile also checks the CRC and rejects overlapping member data.
            elf = archive.read(entry)
            if memoryview(data)[start:start+size] != elf:
                raise ValueError("stored bytes disagree with ZIP directory")
            code.extend(elf_code(elf, start))
    return code


def fields(path, expected):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected.lower():
        raise ValueError("release SHA-256 mismatch")
    if path.suffix == ".so":
        code = elf_code(data)
    elif path.suffix == ".apk":
        code = apk_code(data)
    else:
        raise ValueError("expected .apk or .so")
    pins = r"\n".join(hashlib.sha256(data[i:i+CHUNK]).hexdigest()
                      for i in range(0, len(data), CHUNK))
    ranges = ", ".join(f"({offset}, {length:#x})" for offset, length in sorted(code))
    return f'size: {len(data)},\npins: "{pins}",\ncode: &[{ranges}],'


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    parser.add_argument("--sha256", required=True, help="independently verified release SHA-256")
    args = parser.parse_args()
    try:
        print(fields(args.file, args.sha256))
    except (OSError, ValueError, zipfile.BadZipFile, NotImplementedError) as error:
        parser.error(str(error))
