#!/usr/bin/env python3
"""Offline verification of the NVCEC0 launch and its SM120 shader. No CUDA runtime."""
import argparse
from pathlib import Path
import re
import struct
import os
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "drivers/gpu/nvidia"
BINARY = SRC / "gemv.sm120"
MASK = (1 << 32) - 1


def assemble(ptxas, tmp):
    """Extract a stand-alone text image only if its ABI matches launch.rs."""
    obj = tmp / "gemv.cubin"
    subprocess.run([ptxas, "-arch=sm_120", "-O3", "-v", SRC / "gemv.ptx", "-o", obj], check=True)
    data = obj.read_bytes()
    assert data[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", data, 18)[0] == 190
    offset, = struct.unpack_from("<Q", data, 40)
    stride, n, names = struct.unpack_from("<3H", data, 58)

    def section(i):
        base = offset + stride * i
        start, size = struct.unpack_from("<QQ", data, base + 24)
        return data[start:start + size]

    strings = section(names)
    sections = {}
    for i in range(n):
        pos, = struct.unpack_from("<I", data, offset + stride * i)
        name = strings[pos:strings.index(0, pos)].decode()
        sections[name] = section(i)
    assert not any(n.startswith((".rel.text", ".rela.text")) for n in sections)
    assert sections[".nv.constant0.gemv"] == bytes(0x380 + 36)

    def nvinfo(name, kind):
        info = sections[name]
        while info:
            form, attr, size = struct.unpack_from("<BBH", info)
            if attr == kind and form == 4:
                return info[4:4 + size]
            info = info[4 + (size if form == 4 else 0):]
        raise ValueError(f"missing info {kind:#x}")

    assert struct.unpack_from("<I", nvinfo(".nv.info", 0x2f), 4) == (18,)
    assert struct.unpack_from("<I", nvinfo(".nv.info", 0x11), 4) == (0,)
    assert struct.unpack_from("<HH", nvinfo(".nv.info.gemv", 0x0a), 4) == (0x380, 36)
    assert struct.unpack("<III", nvinfo(".nv.info.gemv", 0x10)) == (128, 1, 1)
    code = sections[".text.gemv"]
    assert len(code) == 1408
    return code


def decode(disassembler):
    listing = subprocess.check_output([disassembler, "-b", "SM120", BINARY], text=True)
    instr = {}
    for line in listing.splitlines():
        m = re.match(r"\s*/\*([0-9a-f]+)\*/\s+(@!?P\d+\s+)?([A-Z0-9_.]+)\s*([^&?;]*)", line)
        if m:
            offset, pred, name, args = m.groups()
            instr[int(offset, 16)] = ((pred or "").strip()[1:], name, args.strip().split(", "))
    assert len(instr) == 88
    return instr


def floats(data):
    return [v for v, in struct.iter_unpack("<f", data)]


def run_capture(code, capture):
    """Interpret just the instructions emitted by the pinned assembler.

    Exact small integers and half-integers keep all FP operations exact for
    these fixtures. No hardware scheduler, latency, descriptor-cache policy,
    PCIe transaction or general-purpose SASS emulation is implied.
    """
    raw = capture.read_bytes()
    cb = raw[0x400:0x800]
    assert raw[0x1000:0x1580] == BINARY.read_bytes()
    weights, x, y, cols, rows, op = struct.unpack_from("<QQQIII", cb, 0x380)
    grid, = struct.unpack_from("<I", raw, 0x100 + 39 * 4)
    vector = raw[0x3000:0x3000 + cols * 4]
    matrix = raw[0x3000 + cols * 4:]
    assert len(matrix) == rows * (cols * 4 if op == 1 else cols // 32 * 34)
    assert grid == (rows + 3) // 4
    stores = {}

    def load(va, fmt):
        for base, buf in ((x, vector), (weights, matrix)):
            if base <= va and va + struct.calcsize(fmt) <= base + len(buf):
                return struct.unpack_from(fmt, buf, va - base)[0]
        raise AssertionError(f"out-of-range read {va:#x}")

    for warp in range(grid * 4):
        lanes = [dict(RZ=0, URZ=0) for _ in range(32)]
        live = set(range(32))
        pc = 0
        for _ in range(20000):
            if not live:
                break
            pred, ins, a = code[pc]
            pc += 16
            active = live if not pred else {i for i in live if lanes[i][pred.lstrip("!")] != pred.startswith("!")}
            if ins == "EXIT":
                live = live - active
                continue
            if ins == "BRA":
                assert not active or active == live, "non-uniform branch"
                if active:
                    pc = int(a[0], 0)
                continue
            for lane in active:
                regs = lanes[lane]

                def read(reg):
                    return regs[reg] if reg.startswith(("R", "UR")) else int(reg, 0)

                def high(r):
                    prefix = r[:r.index("R")+1]
                    return prefix + str(int(r[len(prefix):]) + 1)

                def wide(r):
                    if r.startswith(("R", "UR")):
                        return regs[r] | (regs[high(r)] << 32)
                    return int(r, 0)

                dest = a[0]
                pair = False
                if ins.startswith("LDC"):
                    off = int(a[1].split("[")[-1][:-1], 0)
                    pair = ins.endswith(".64")
                    val, = struct.unpack_from("<Q" if pair else "<I", cb, off)
                elif ins == "S2R":
                    val = {"SR_TID.X": (warp % 4) * 32 + lane, "SR_CTAID.X": warp // 4}[a[1]]
                elif ins in ("SHF.R.U32.HI", "USHF.R.U32.HI"):
                    assert read(a[1]) == 0
                    val = read(a[3]) >> read(a[2])
                elif ins == "LOP3.LUT":
                    assert a[3:] == ["RZ", "0xc0", "!PT"]
                    val = read(a[1]) & read(a[2])
                elif ins.startswith("IMAD"):
                    pair = ins == "IMAD.WIDE.U32"
                    val = read(a[1]) * read(a[2]) + (wide(a[3]) if pair else read(a[3]))
                    if ins == "IMAD.HI.U32":
                        val >>= 32
                elif ins.startswith("ISETP"):
                    lhs, rhs = read(a[2]), read(a[3])
                    val = {"EQ": lhs == rhs, "GE": lhs >= rhs, "GT": lhs > rhs,
                           "NE": lhs != rhs}[ins.split(".")[1]]
                elif ins in ("MOV", "UMOV"):
                    val = read(a[1])
                elif ins in ("IADD3", "UIADD3"):
                    val = sum(map(read, a[3:]))
                elif ins == "IADD.64":
                    pair = True
                    val = wide(a[1]) + wide(a[2])
                elif ins == "HFMA2":
                    assert a[1:] == ["-RZ", "RZ", "0", "0"]
                    val = 0.0
                elif ins.startswith(("LDG", "STG")):
                    addr = a[0] if ins == "STG.E" else a[1]
                    m = re.fullmatch(r"desc\[UR6\]\[(R\d+)\.64(?:\+(0x[0-9a-f]+))?\]", addr)
                    assert m and wide("UR6") == 0
                    va = wide(m[1]) + int(m[2] or "0", 0)
                    if ins == "STG.E":
                        assert va not in stores and y <= va < y + 4 * rows and va % 4 == 0
                        stores[va] = read(a[1])
                        continue
                    val = load(va, {"LDG.E": "<f", "LDG.E.U16": "<H", "LDG.E.S8": "<b"}[ins])
                elif ins == "HADD2.F32":
                    assert a[1] == "-RZ" and a[2].endswith(".H0_H0")
                    val, = struct.unpack("<e", struct.pack("<H", read(a[2].split(".")[0])))
                elif ins == "I2FP.F32.S32":
                    val = float(read(a[1]))
                elif ins == "FMUL":
                    val = read(a[1]) * read(a[2])
                elif ins == "FFMA":
                    val = read(a[1]) * read(a[2]) + read(a[3])
                elif ins == "FADD":
                    val = read(a[1]) + read(a[2])
                elif ins == "SHFL.DOWN":
                    assert len(live) == 32 and a[1] != a[2]
                    src = lane + read(a[3])
                    dest = a[1]
                    val = lanes[src if src <= read(a[4]) else lane][a[2]]
                else:
                    raise AssertionError(ins)
                if pair:
                    regs[high(dest)] = (val >> 32) & MASK
                regs[dest] = val & MASK if type(val) is int and ins != "LDG.E.S8" else val
        else:
            raise TimeoutError("instruction limit")

    # Independent reference, dense dot products in row-major order.
    dense = floats(matrix) if op == 1 else [
        scale * q for scale, *quants in struct.iter_unpack("<e32b", matrix) for q in quants]
    values = floats(vector)
    for row in range(rows):
        expect = sum(v * w for v, w in zip(values, dense[row*cols:(row+1)*cols]))
        assert stores[y + row * 4] == expect, (row, expect, stores[y + row * 4])
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ptxas", default="ptxas")
    parser.add_argument("--nvdisasm", default="nvdisasm")
    parser.add_argument("--regenerate", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError("run without python -O to keep all checks enabled")
    with tempfile.TemporaryDirectory() as work:
        tmp = Path(work)
        code = assemble(args.ptxas, tmp)
        if args.regenerate:
            BINARY.write_bytes(code)
        assert BINARY.read_bytes() == code, "different shader, check CUDA toolkit release"
        instructions = decode(args.nvdisasm)
        subprocess.run(["rustc", "--edition=2021", "--test", ROOT / "tests/graphics/nvidia.rs",
                        "-o", tmp / "channel"], check=True)
        subprocess.run([tmp / "channel"], env=dict(os.environ, NV_CAPTURE=work), check=True)
        rows = sum(run_capture(instructions, tmp / f"{n}.bin") for n in range(18))
        print(f"PASS SM120 assembly, disassembly and {rows} rows in 18 captured launches (CPU model)")


if __name__ == "__main__":
    main()
