"""Flatten the physical LOAD segments of an anyOS AArch64 kernel at build time."""
from pathlib import Path
from struct import unpack_from
import sys

source, dest = map(Path, sys.argv[1:])
data = source.read_bytes()
ident, kind, machine, version, entry, offset, _, _, _, size, count = unpack_from(
    "<16sHHIQQQIHHH", data)
if (ident[:7] != b"\x7fELF\x02\x01\x01" or (kind, machine, version) != (2, 183, 1)
        or size != 56 or offset + count * size > len(data)):
    sys.exit("Expected an AArch64 ELF64 executable")
base = end = 0x40400000
executable = False
with (dest / "kernel.bin").open("wb") as out:
    for i in range(count):
        tag, flags, start, virt, addr, length, mem, _ = unpack_from(
            "<II6Q", data, offset + i * size)
        if tag != 1 or mem == 0:
            continue
        if addr < end or addr + mem > 0x80000000 or length > mem or start + length > len(data):
            sys.exit("Invalid or overlapping kernel LOAD segments")
        end = addr + mem
        if flags & 1 and virt == addr and addr <= entry < addr + length:
            executable = True
        if length:
            out.seek(addr - base)
            out.write(data[start:start + length])
if not executable or entry % 4:
    sys.exit("Kernel needs a physical entry point in executable memory")
(dest / "kernel.h").write_text(
    f"#define ENTRY {entry:#x}ULL\n#define KERNEL_END {end:#x}ULL\n")
