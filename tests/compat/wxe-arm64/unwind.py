#!/usr/bin/env python3
"""Build a Windows ARM64 DLL offline and test its unwind metadata on the host.

Use the instructions as an independent description of register saves at each PC.
Only the native test harness executes. The generated DLL is input data.
"""
from pathlib import Path
import re
from struct import unpack_from
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ARM = HERE.parents[2] / "libs/libwxecore/arm64"
TARGET = "aarch64-pc-windows-msvc"


def build():
    cc = ["clang", "-target", TARGET, "-O2", "-ffreestanding", "-funwind-tables",
          "-fno-stack-protector", "-mno-stack-arg-probe", "-c", HERE / "unwind-frames.c"]
    subprocess.run([*cc, "-o", "frames.obj"], check=True)
    subprocess.run([*cc, "-DFRAMED", "-fno-omit-frame-pointer", "-mno-omit-leaf-frame-pointer",
                    "-o", "paired.obj"], check=True)
    subprocess.run(["clang", "-target", TARGET, "-c", HERE / "unwind-split.s",
                    "-o", "split.obj"], check=True)
    subprocess.run(["lld-link", "/machine:arm64", "/nodefaultlib", "/dll", "/noentry",
                    "/opt:noicf", "/threads:1", "/out:frames.dll", "/export:split", "/export:quads",
                    "frames.obj", "paired.obj", "split.obj"], check=True)


def map_image():
    raw = Path("frames.dll").read_bytes()
    pe, = unpack_from("<I", raw, 60)
    count, = unpack_from("<H", raw, pe + 6)
    opt_size, = unpack_from("<H", raw, pe + 20)
    opt = pe + 24
    base, = unpack_from("<Q", raw, opt + 24)
    size, headers = unpack_from("<II", raw, opt + 56)
    pdata, length = unpack_from("<II", raw, opt + 112 + 8 * 3)
    image = bytearray(size)
    image[:headers] = raw[:headers]
    for i in range(count):
        addr, n, off = unpack_from("<III", raw, opt + opt_size + 40 * i + 12)
        image[addr:addr+n] = raw[off:off+n]
    Path("image.bin").write_bytes(image)
    return base, {unpack_from("<I", image, row)[0]: row for row in range(pdata, pdata + length, 8)}


def samples(ops):
    # Positive distances below caller SP. For an in-flight save, poison the
    # register and require the decoder to recover it from the correct slot.
    depth = fp = 0
    slots = [0] * 20
    branch = None
    for op in ops:
        yield depth, fp, slots.copy()
        mem = re.fullmatch(r"(stp|ldp|str|ldr) ([xdq]\d+)(?:, ([xdq]\d+))?, "
                           r"\[sp(?:, #(-?\d+))?\](!)?(?:, #(\d+))?", op)
        adjust = re.fullmatch(r"(sub|add) (sp|x29), sp, #(\d+)(, lsl #12)?", op)
        if mem:
            action, first, second, delta, pre, post = mem.groups()
            pos = depth - int(delta or 0)
            if pre:
                depth = pos
            for reg in filter(None, [first, second]):
                index = int(reg[1:]) + (-19 if reg[0] == "x" else 4)
                if action.startswith("st"):
                    slots[index] = pos
                else:
                    if slots[index] != pos:
                        raise ValueError(f"unmatched restore {op}")
                    slots[index] = 0
                    if reg == "x29":
                        fp = 0
                pos -= 16 if reg[0] == "q" else 8
            depth -= int(post or 0)
        elif adjust:
            sign, dest, n, shift = adjust.groups()
            value = int(n) << (12 if shift else 0)
            new = depth + (value if sign == "sub" else -value)
            if dest == "sp":
                depth = new
            else:
                fp = new
        elif op.startswith("cbz "):
            branch = depth, fp, slots.copy()
        elif op == "ret":
            if depth or any(slots):
                raise ValueError("unbalanced generated frame")
            if branch:
                depth, fp, slots = branch
                branch = None
        elif not op.startswith(("nop", "mov w8,", "mov x9,", "strb w8,")):
            raise ValueError(f"unrecognized fixture instruction: {op}")


def vectors():
    base, table = map_image()
    asm = subprocess.check_output(["llvm-objdump", "-d", "--no-show-raw-insn",
                                   "--no-print-imm-hex", "frames.dll"], text=True)
    names = {"packed", "vector", "small", "large", "paired", "split", "quads"}
    blocks = re.split(r"^([0-9a-f]+) <(\w+)>:\n", asm, flags=re.M)
    with Path("samples.inc").open("w") as out:
        for addr, name, body in zip(blocks[1::3], blocks[2::3], blocks[3::3]):
            names.remove(name)
            row = table.pop(int(addr, 16) - base)
            ops = [" ".join(line.split("//")[0].split())
                   for line in re.findall(r"^[0-9a-f]+:\s+(.+)$", body, re.M)]
            end = len(ops) - ops[::-1].index("ret")
            for i, (sp, fp, saved) in enumerate(samples(ops[:end])):
                values = ", ".join(map(str, saved))
                out.write(f'{{"{name}", {row}, {end*4}, {i*4}, {sp}, {fp}, {{{values}}}}},\n')
    if names or table:
        raise ValueError(f"missing exports or unexpected runtime functions: {names}, {table}")


def main():
    build()
    vectors()
    subprocess.run(["clang", "-std=c11", "-O2", "-Wall", "-Wextra", "-I", ARM, "-I", ".",
                    HERE / "unwind-host.c", ARM / "unwind.c", "-o", "check"], check=True)
    subprocess.run(["./check"], check=True)


if __name__ == "__main__":
    import os
    with tempfile.TemporaryDirectory() as work:
        os.chdir(work)
        main()
