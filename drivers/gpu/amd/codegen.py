#!/usr/bin/env python3
"""Regenerate trusted GEMV, grid and Glassy programs with LLVM. No device or ROCm runtime required."""
import argparse
from itertools import product
from pathlib import Path
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def compile_program(work, arch, unit):
    obj = work / (unit + ".o")
    co = work / (unit + ".co")
    subprocess.run(["clang", "-target", "amdgcn-amd-amdhsa", "-mcpu=" + arch, "-O2",
                    "-nogpulib", "-x", "cl", "-c", HERE / (unit + ".cl"), "-o", obj], check=True)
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
    kernels = ("gemv_f32", "gemv_q8") if unit == "gemv" else ("grid_u32",) if unit == "grid" else ("glass_bgra",)
    if len(descriptors) != len(kernels) * 64 or not 256 <= gap <= 16384:
        raise ValueError("unexpected kernel descriptor layout")
    symbols = subprocess.check_output(["llvm-nm", "--defined-only", co], text=True)
    symbols = {parts[2]: int(parts[0], 16) for parts in map(str.split, symbols.splitlines())
               if len(parts) == 3}
    for i, name in enumerate(kernels):
        kd = i * 64
        group, private, args, _, entry = struct.unpack_from("<IIIIq", descriptors, kd)
        if ((group, private, args) != (0, 0, 32) or symbols[name+".kd"] != base + kd
                or symbols[name] != base + kd + entry or symbols[name] % 256
                or not text_va <= symbols[name] < text_va + len(text)):
            raise ValueError("unexpected AMDHSA ABI for " + name)
    # AMDHSA .rodata is only 64-byte aligned. Align the executable code
    # to 256 bytes on upload and fix the descriptor-relative displacements.
    padding = (-gap) % 256
    descriptors = bytearray(descriptors)
    for i in range(len(kernels)):
        off = i * 64 + 16
        entry, = struct.unpack_from("<q", descriptors, off)
        struct.pack_into("<q", descriptors, off, entry + padding)
    return descriptors + bytes(gap + padding - len(descriptors)) + text


# Keep one copy per byte-identical group. A compiler change that
# separates sibling targets must stop regeneration before writing files.
GROUPS = {
    "gfx1010": ("gfx1011", "gfx1012"),
    "gfx1036": ("gfx1030", "gfx1031", "gfx1032", "gfx1034", "gfx1035"),
    "gfx1100": ("gfx1102",),
    "gfx1101": ("gfx1103",),
    "gfx1150": ("gfx1151", "gfx1152"),
    "gfx1200": ("gfx1201",),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare without writing")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        images = {}
        for name, arch in product(("gemv", "grid", "glass"), GROUPS):
            binary = compile_program(Path(work), arch, name)
            for sibling in GROUPS[arch]:
                if binary != compile_program(Path(work), sibling, name):
                    raise SystemExit(f"{name} needs a separate image for {sibling}")
            images[name, arch] = binary
        for (name, arch), binary in images.items():
            dst = HERE / (name + "." + arch)
            if args.check:
                if dst.read_bytes() != binary:
                    raise SystemExit(f"{arch} program differs, check LLVM versions")
            else:
                dst.write_bytes(binary)
            print(name, arch, len(binary), "bytes")


if __name__ == "__main__":
    main()
