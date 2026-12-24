#!/usr/bin/env python3
"""flags.py WORK QEMU RUN: every condition after every kind of comparison.

Branches forward and back and conditional selects use the flags of the host if
they still are there. The result must be the same as in QEMU.
"""
from pathlib import Path
import shlex
import subprocess
import sys

work, qemu, run = Path(sys.argv[1]), shlex.split(sys.argv[2]), shlex.split(sys.argv[3])
CONDITIONS = "eq ne cs cc mi pl vs vc hi ls ge lt gt le".split()
VALUES = [0, 1, 2, 0x7fffffff, 0x80000000, 0xffffffff, 0x7fffffffffffffff, 0x8000000000000000, 0xffffffffffffffff]
# x1 and x2 are the operands, x9 gets the result of the operation.
MAKERS = [f"{op} {r}9, {r}1, {b}" for r in "wx" for op, b in (
    ("subs", f"{r}2"), ("adds", f"{r}2"), ("subs", "#1"), ("adds", "#1"), ("subs", "#0"), ("ands", f"{r}2"), ("bics", f"{r}2"),
    ("adcs", f"{r}2"), ("sbcs", f"{r}2"))]
MAKERS += [f"cmp {r}1, {r}2" for r in "wx"] + [f"cmn {r}1, {r}2" for r in "wx"] + [f"tst {r}1, {r}2" for r in "wx"]
MAKERS += ["cmp x1, x2\n ccmp x1, #3, #5, ne", "cmp x1, x2\n ccmn w2, w1, #10, lt", "cmp x1, x2\n cset x9, hi", "cmp x1, x2\n csel x9, x1, xzr, ls",
           "fmov d0, x1\n fmov d1, x2\n fcmp d0, d1", "subs x9, x1, x2\n mov x1, #0", "subs x9, x1, x2\n add x9, x9, #1",
           "subs x9, x1, x2\n mrs x10, nzcv", "subs x1, x1, x2", "msr nzcv, x1", "subs x9, x1, x2\n mov x9, sp\n eor x9, x9, x9"]
code, n = [], 0
for maker in MAKERS:
    code.append(".p2align 4\n")
    for c in CONDITIONS:
        n += 1
        # Forward, back, both selects, and select followed by a branch.
        code.append(f"""
 ldp x1, x2, [x20]
 cmn xzr, xzr
 {maker}
 b.{c} 1f
 add x19, x19, #1
1: eor x19, x19, x9
 ror x19, x19, #7
 mov x11, #0
2: add x11, x11, #1
 cmp x11, #3
 b.eq 3f
 ldp x1, x2, [x20]
 {maker}
 b.{c} 2b
3: add x19, x19, x11, lsl #5
 ldp x1, x2, [x20]
 {maker}
 csel x12, x1, x20, {c}
 cset w13, {c}
 csinv x14, x2, xzr, {c}
 b.{c} 4f
 eor x19, x19, #0xff00
4: cmp x12, x20
 cinc x19, x19, eq
 add x19, x19, x13, lsl #9
 eor x19, x19, x14
 mrs x9, nzcv
 eor x19, x19, x9
 ror x19, x19, #11
""")
pairs = "\n".join(f" .quad {a:#x}, {b:#x}" for a in VALUES for b in VALUES)
source = f""".globl _start
_start: mov x19, #0
 adr x21, back
 ldr x20, =pairs
 ldr x22, =pairs_end
again: b tests
back: str x19, [sp, #-16]!
 mov x0, #1
 mov x1, sp
 mov x2, #8
 mov x8, #64
 svc #0
 add sp, sp, #16
 add x20, x20, #16
 cmp x20, x22
 b.ne again
 mov x0, #0
 mov x8, #93
 svc #0
.ltorg
tests:
{"".join(code)}
 br x21
.data
.p2align 4
pairs:
{pairs}
pairs_end:
"""
(work / "flags.S").write_text(source)
subprocess.run(["clang", "--target=aarch64-linux-gnu", "-nostdlib", "-static", "-fuse-ld=lld", "-fno-pic", work / "flags.S", "-o", work / "flags"], check=True)
expected, got = (subprocess.run([*c, work / "flags"], check=True, capture_output=True, timeout=120).stdout for c in (qemu, run))
if len(expected) != 8 * len(VALUES) ** 2 or expected != got:
    different = [i for i in range(len(expected) // 8) if expected[i * 8:i * 8 + 8] != got[i * 8:i * 8 + 8]]
    sys.exit(f"flags: {len(different)} of {len(expected) // 8} pairs of values differ, first {different[:3]}")
print(f"flags: {n} cases with {len(VALUES) ** 2} pairs of values ok")
