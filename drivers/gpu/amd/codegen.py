#!/usr/bin/env python3
"""Regenerate trusted GEMV programs with LLVM. No device or ROCm runtime required."""
import argparse
from pathlib import Path
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def compile_program(work, arch):
    obj = work / "gemv.o"
    co = work / "gemv.co"
    subprocess.run(["clang", "-target", "amdgcn-amd-amdhsa", "-mcpu=" + arch, "-O2",
                    "-nogpulib", "-x", "cl", "-c", HERE / "gemv.cl", "-o", obj], check=True)
    subprocess.run(["ld.lld", "-shared", obj, "-o", co], check=True)

    # Keep the linked relative entry addresses intact. Load .rodata and
    # .text together at a 256-byte-aligned base. Padding is zero-filled.
    data = co.read_bytes()
    if data[:6] != b"\x7fELF\x02\x01" or struct.unpack_from("<H", data, 18)[0] != 224:
        raise ValueError("expected little-endian ELF64 AMDGPU")
    start, = struct.unpack_from("<Q", data, 40)
    size, count, names = struct.unpack_from("<HHH", data, 58)
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, start + i * size) for i in range(count)]
    strings = sections[names][4]
    by_name = {}
    for off, kind, flags, va, pos, n, link, _, _, step in sections:
        if not flags & 2:
            continue
        if kind in (4, 9):
            raise ValueError("kernel image still has relocations")
        name = data[strings+off:].split(b"\0", 1)[0].decode()
        by_name[name] = va, data[pos:pos+n]
    base, descriptors = by_name[".rodata"]
    text_va, text = by_name[".text"]
    gap = text_va - base
    if len(descriptors) != 128 or not 256 <= gap <= 16384 or gap % 256:
        raise ValueError("unexpected kernel descriptor layout")
    symbols = subprocess.check_output(["llvm-nm", "--defined-only", co], text=True)
    symbols = {parts[2]: int(parts[0], 16) for parts in map(str.split, symbols.splitlines())
               if len(parts) == 3}
    for i, name in enumerate(("gemv_f32", "gemv_q8")):
        kd = i * 64
        group, private, args, _, entry = struct.unpack_from("<IIIIq", descriptors, kd)
        if ((group, private, args) != (0, 0, 32) or symbols[name+".kd"] != base + kd
                or symbols[name] != base + kd + entry or symbols[name] % 256
                or not text_va <= symbols[name] < text_va + len(text)):
            raise ValueError("unexpected AMDHSA ABI for " + name)
    return descriptors + bytes(gap - len(descriptors)) + text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare without writing")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        for arch in ("gfx1036", "gfx1100"):
            binary = compile_program(Path(work), arch)
            dst = HERE / ("gemv." + arch)
            if args.check:
                if dst.read_bytes() != binary:
                    raise SystemExit(f"{arch} program differs, check LLVM versions")
            else:
                dst.write_bytes(binary)
            print(arch, len(binary), "bytes")


if __name__ == "__main__":
    main()
