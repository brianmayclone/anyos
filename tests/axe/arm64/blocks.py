#!/usr/bin/env python3
"""blocks.py WORK SEED COUNT QEMU RUN: random programs with branches, loops and memory.

A translation goes on behind branches, keeps values in registers across them and
writes them only where the program leaves. COUNT functions run with several sets
of registers, afterwards all registers, the flags and the memory have to be the
same as in QEMU. In the last round the end of the memory is near: an access that
faults has to leave all registers as they were before the instruction.
"""
from pathlib import Path
import os
import random
import shlex
import subprocess
import sys

work, rng, count, qemu, run = Path(sys.argv[1]), random.Random(int(sys.argv[2])), int(sys.argv[3]), shlex.split(sys.argv[4]), shlex.split(sys.argv[5])
CONDITIONS = "eq ne cs cc mi pl vs vc hi ls ge lt gt le".split()
SETS = 12

# x0 to x15 and v0 to v15 are the program's. x16, x17: addresses, x20: 4 KiB of memory, x21, x22, x24: loops.
# x18: where a program returns to, x23: the stack pointer of the harness.
R = lambda: rng.randrange(16)
W = lambda: rng.choice("wx")
C = lambda: rng.choice(CONDITIONS)


def integer():
    w = W()
    bits = 32 if w == "w" else 64
    d, n, m, a = (f"{w}{R()}" for _ in range(4))
    return rng.choice([
        lambda: f"{rng.choice(['add', 'sub', 'adds', 'subs', 'and', 'ands', 'orr', 'eor', 'bic', 'orn'])} {d}, {n}, {m}",
        lambda: f"{rng.choice(['add', 'sub', 'eor', 'subs'])} {d}, {n}, {m}, {rng.choice(['lsl', 'lsr', 'asr'])} #{rng.randrange(bits)}",
        lambda: f"{rng.choice(['add', 'sub', 'adds', 'subs'])} {d}, {n}, #{rng.choice([0, 1, 4, 255, 4095])}",
        lambda: f"{rng.choice(['lsl', 'lsr', 'asr', 'ror'])} {d}, {n}, #{rng.randrange(bits)}",
        lambda: f"{rng.choice(['lsl', 'lsr', 'asr', 'ror'])} {d}, {n}, {m}",
        lambda: f"{rng.choice(['mul', 'udiv', 'sdiv'])} {d}, {n}, {m}",
        lambda: f"madd {d}, {n}, {m}, {a}",
        lambda: f"mov {d}, {n}",
        lambda: f"mov {d}, #{rng.choice([0, 1, 77, 65535])}",
        lambda: f"{rng.choice(['sxtw', 'sxth', 'sxtb'])} x{R()}, w{R()}",
        lambda: f"{rng.choice(['uxth', 'uxtb'])} w{R()}, w{R()}",
        lambda: f"add x{R()}, x{R()}, w{R()}, {rng.choice(['uxtw', 'sxtw'])} #{rng.randrange(4)}",
        lambda: f"clz {d}, {n}",
        lambda: f"adc {d}, {n}, {m}",
        lambda: f"extr {d}, {n}, {m}, #{rng.randrange(bits)}",
    ])()


def number():
    f = rng.choice("sd")
    d, n, m, a = (f"{f}{R()}" for _ in range(4))
    return rng.choice([
        lambda: f"{rng.choice(['fadd', 'fsub', 'fmul', 'fdiv', 'fmin', 'fmaxnm'])} {d}, {n}, {m}",
        lambda: f"{rng.choice(['fneg', 'fabs', 'fsqrt', 'fmov'])} {d}, {n}",
        lambda: f"fmadd {d}, {n}, {m}, {a}",
        lambda: f"scvtf {d}, {W()}{R()}",
        lambda: f"fcvtzs {W()}{R()}, {n}",
        lambda: f"fmov {d}, {'w' if f == 's' else 'x'}{R()}",
        lambda: f"fmov {'w' if f == 's' else 'x'}{R()}, {n}",
        lambda: f"fcvt d{R()}, s{R()}",
        lambda: f"fcvt s{R()}, d{R()}",
        lambda: f"{rng.choice(['add', 'mul', 'sub'])} v{R()}.4s, v{R()}.4s, v{R()}.4s",
        lambda: f"mov v{R()}.s[{rng.randrange(4)}], v{R()}.s[{rng.randrange(4)}]",
        lambda: f"mov v{R()}.d[{rng.randrange(2)}], x{R()}",
        lambda: f"mov v{R()}.16b, v{R()}.16b",
        lambda: f"dup v{R()}.2d, v{R()}.d[{rng.randrange(2)}]",
        lambda: f"fcsel {d}, {n}, {m}, {C()}",
    ])()


def memory():
    kind, size = rng.choice([("b", 1), ("h", 2), ("w", 4), ("x", 8), ("s", 4), ("d", 8), ("q", 16), ("w", 4), ("x", 8)])
    reg = lambda: ("w" if kind in "bh" else kind) + str(R())
    op = rng.choice(["ldr", "str"]) + (kind if kind in "bh" else "")
    if op.startswith("ldr") and kind in "bhw" and rng.random() < 0.3:
        op, reg = f"ldrs{kind}", (lambda: f"x{R()}")
    shift = {1: 0, 2: 1, 4: 2, 8: 3, 16: 4}[size]
    scale = f", lsl #{shift}" if shift and rng.random() < 0.6 else ""
    limit = 2048 >> (shift if scale else 0)
    index = limit - 1
    return rng.choice([
        lambda: f"{op} {reg()}, [x20, #{rng.randrange(64) * size}]",
        lambda: f"{op.replace('r', 'ur', 1)} {reg()}, [x20, #{rng.randrange(0, 255)}]",
        lambda: f"and x16, x{R()}, #{index:#x}\n {op} {reg()}, [x20, x16{scale}]",
        lambda: f"and w16, w{R()}, #{index:#x}\n {op} {reg()}, [x20, w16, uxtw{' #' + str(shift) if scale else ''}]",
        lambda: f"add x17, x20, #{rng.randrange(1024, 2048)}\n {op} {reg()}, [x17], #{rng.randrange(-200, 200)}\n {op} {reg()}, [x17, #{rng.randrange(-50, 50)}]!",
        lambda: f"and x16, x{R()}, #0x3f8\n add x17, x20, x16, lsl #1\n {op} {reg()}, [x17, #{rng.randrange(8) * size}]\n {op} {reg()}, [x17, #{rng.randrange(8) * size}]",
        # If the second half faults, the first vector register is unknown. QEMU has loaded it.
        lambda: "ldp {k}{}, {k}{}, [x20, #{}]".format(*rng.sample(range(16), 2), rng.randrange(16) * 16, k=rng.choice("wx")),
        lambda: "stp {k}{}, {k}{}, [x20, #{}]".format(*rng.sample(range(16), 2), rng.randrange(16) * 16, k=rng.choice("wxdq")),
        lambda: "ldp {k}{}, {k}{}, [x20]".format(*rng.sample(range(16), 2), k=rng.choice("dq")) if random_pairs else integer(),
    ])()


def comparison():
    w, f = W(), rng.choice("sd")
    return rng.choice([
        lambda: f"cmp {w}{R()}, {w}{R()}",
        lambda: f"cmp {w}{R()}, #{rng.choice([0, 1, 200])}",
        lambda: f"cmn {w}{R()}, {w}{R()}",
        lambda: f"tst {w}{R()}, {w}{R()}",
        lambda: f"subs {w}{R()}, {w}{R()}, #1",
        lambda: f"cmp x{R()}, x{R()}\n ccmp {w}{R()}, {w}{R()}, #{rng.randrange(16)}, {C()}",
        lambda: f"fcmp {f}{R()}, {f}{R()}",
        lambda: f"fcmp {f}{R()}, #0.0",
    ])()


def selection():
    w = W()
    return rng.choice([
        lambda: f"{rng.choice(['csel', 'csinc', 'csinv', 'csneg'])} {w}{R()}, {w}{R()}, {w}{R()}, {C()}",
        lambda: f"cset {w}{R()}, {C()}",
    ])()


def call():
    return f"bl leaf{rng.randrange(LEAVES)}" if calls else integer()


def plain():
    return rng.choices([integer, number, memory, comparison, selection, call], [6, 3, 4, 1, 2, 1])[0]()


LEAVES = 64
calls = True


def leaf(n):
    """A function to be called: short ones become part of the block of the caller."""
    global calls, labels
    calls = False
    kind = rng.random()
    if kind < 0.1 and n:
        return [f"b leaf{rng.randrange(n)}"]
    if kind < 0.2 and n:
        return [f"adr x16, leaf{rng.randrange(n)}", "br x16"]
    lines = []
    for _ in range(rng.choice([0, 1, 1, 2, 2, 3, 8])):
        labels += 1
        lines += [plain() for _ in range(rng.randrange(4))]
        if rng.random() < 0.6:
            here = f".L{labels}"
            lines += [rng.choice([comparison() + f"\n b.{C()} {here}", f"cbz {W()}{R()}, {here}", f"tbnz x{R()}, #{rng.randrange(64)}, {here}"])]
            lines += [plain() for _ in range(rng.randrange(1, 4))] + rng.choice([[], [], ["ret"]]) + [f"{here}:"]
    if kind < 0.3:
        lines = [f"mov x24, #{rng.randrange(1, 5)}", f".Lb{n}:"] + [l for l in lines if l != "ret"] + ["sub x24, x24, #1", f"cbnz x24, .Lb{n}"]
    elif kind < 0.5 and n:
        lines = ["str x30, [sp, #-16]!"] + [l for l in lines if l != "ret"] + [f"bl leaf{rng.randrange(n)}"] + [plain()] + ["ldr x30, [sp], #16"]
    elif kind < 0.6:
        lines = ["mov x17, x30"] + [integer(), "mov x30, x17"]
    elif kind < 0.65:
        lines += [f"add x{R()}, x30, #4"]
    calls = True
    return lines + ["ret"]


random_pairs = int(sys.argv[2]) % 4 == 0  # then without faults
labels = 0


def part(depth):
    """Some instructions, perhaps with a branch over others or a loop."""
    global labels
    lines = [plain() for _ in range(rng.randrange(4))]
    choice = rng.random()
    if choice < 0.55:
        labels += 1
        here = f".L{labels}"
        if rng.random() < 0.7:
            lines += [comparison()] + [rng.choice([memory, selection, integer, number])() for _ in range(rng.choice([0, 0, 0, 1, 2]))]
            lines.append(f"b.{C()} {here}")
        else:
            w = W()
            lines.append(rng.choice([f"cbz {w}{R()}, {here}", f"cbnz {w}{R()}, {here}",
                                     f"{rng.choice(['tbz', 'tbnz'])} x{R()}, #{rng.randrange(64)}, {here}"]))
        lines += [plain() for _ in range(rng.randrange(1, 5))]
        lines.append(f"{here}:")
    elif choice < 0.8 and depth < 2:
        labels += 1
        here, counter = f".L{labels}", f"x{21 + depth}"
        lines += [f"mov {counter}, #{rng.randrange(1, 9)}", f"{here}:"]
        for _ in range(rng.randrange(1, 4)):
            lines += part(depth + 1)
        lines += rng.choice([[f"subs {counter}, {counter}, #1", f"b.ne {here}"], [f"sub {counter}, {counter}, #1", f"cbnz {counter}, {here}"]])
    return lines


HARNESS = r'''
typedef unsigned long u64;typedef unsigned u32;
static long sys(long n,long a,long b,long c){register long x8 asm("x8")=n,x0 asm("x0")=a,x1 asm("x1")=b,x2 asm("x2")=c;asm volatile("svc 0":"+r"(x0):"r"(x8),"r"(x1),"r"(x2):"memory");return x0;}
struct S{u64 v[32],x[16],nzcv,pad;}s;static u64 mem[1536] __attribute__((aligned(4096)));u64 fault_pc;extern char after[];extern void(*const table[])(void);void enter(struct S*,u64*,void(*)(void));
static void handler(int n,void*i,char*c){fault_pc=*(u64*)(c+440);*(u64*)(c+440)=(u64)after;}
static void prepare(void){if(sys(5001,(long)after,(long)&fault_pc,(long)(mem+1024))){sys(226,(long)(mem+1024),4096,0);struct{void*h;u64 f,r,m;}a={handler,4,0,0};
register long x8 asm("x8")=134,x0 asm("x0")=11,x1 asm("x1")=(long)&a,x2 asm("x2")=0,x3 asm("x3")=8;asm volatile("svc 0":"+r"(x0):"r"(x8),"r"(x1),"r"(x2),"r"(x3):"memory");}}
static u64 q;static u64 r(void){q^=q<<13;q^=q>>7;q^=q<<17;return q*0x2545F4914F6CDD1Dul;}
static u64 value(void){u64 a=r();switch(a>>61){case 0:return a&1;case 1:return a&0xff;case 2:return (u64)(long)(int)(a&0xffff)-32768;case 3:return 0x3ff0000000000000+(a<<40>>8);case 4:return 0x3f800000+(a&0xffffff)|(u64)0x40000000<<32;default:return a;}}
static u32 faulted;static void line(u32 i,u64 h){char b[32];int k=0;for(int j=28;j>=0;j-=4)b[k++]="0123456789abcdef"[i>>j&15];b[k++]=' ';for(int j=60;j>=0;j-=4)b[k++]="0123456789abcdef"[h>>j&15];b[k++]='\n';sys(64,1,(long)b,k);}
void run(void){if(FAULTS)prepare();for(u32 f=0;table[f];f++){q=88172645463325252ul+f;u64 h=1;for(int n=0;n<SETS;n++){for(int i=0;i<1024;i++)mem[i]=value();for(int i=0;i<32;i++)s.v[i]=value();for(int i=0;i<16;i++)s.x[i]=value();s.nzcv=r()&0xf0000000;fault_pc=0;enter(&s,FAULTS?(u64*)((char*)(mem+1024)-r()%2200):mem+256,table[f]);h=(h^fault_pc)*0x100000001b3ul;faulted+=!!fault_pc;
for(u32 i=0;i<sizeof s/8;i++){h=(h^((u64*)&s)[i])*0x100000001b3ul;h^=h>>31;}for(int i=0;i<1024&&!fault_pc;i++){h=(h^mem[i])*0x100000001b3ul;h^=h>>31;}}line(f,h);}line(faulted,0);sys(93,0,0,0);}
'''
leaves = [leaf(n) for n in range(LEAVES)]
functions = []
for n in range(count):
    lines = []
    while len(lines) < 25:
        lines += part(0)
    functions.append(lines)
asm = [".arch armv8-a", ".globl _start", "_start: bl run", ".globl enter", "enter: stp x29,x30,[sp,#-80]!", " stp x19,x20,[sp,#16]", " stp x21,x22,[sp,#32]",
       " stp d8,d9,[sp,#48]", " stp x23,x24,[sp,#64]", " mov x23,sp", " mov x19,x0", " mov x20,x1", " mov x18,x2"]
asm += [f" ldp q{i},q{i + 1},[x19,#{i * 16}]" for i in range(0, 16, 2)] + [" ldr x0,[x19,#384]", " msr nzcv,x0", " add x17,x19,#256"]
asm += [f" ldp x{i},x{i + 1},[x17,#{i * 8}]" for i in range(0, 16, 2)] + [" mov x30,x18", " mov x18,#0", " blr x30", ".globl after", "after:", " mov sp,x23", " str x30,[x19,#392]"]
asm += [f" stp q{i},q{i + 1},[x19,#{i * 16}]" for i in range(0, 16, 2)] + [" add x17,x19,#256"]
asm += [f" stp x{i},x{i + 1},[x17,#{i * 8}]" for i in range(0, 16, 2)] + [" mrs x0,nzcv", " str x0,[x19,#384]"]
asm += [" ldp x19,x20,[sp,#16]", " ldp x21,x22,[sp,#32]", " ldp d8,d9,[sp,#48]", " ldp x23,x24,[sp,#64]", " ldp x29,x30,[sp],#80", " ret"]
body = lambda lines: [line if line.endswith(":") else " " + line for line in lines]
for n, lines in enumerate(functions):
    if n % max(1, count // LEAVES) == 0 and n // max(1, count // LEAVES) < LEAVES:  # between the others: some calls go back, some forward
        k = n // max(1, count // LEAVES)
        asm += [f"leaf{k}:"] + body(leaves[k])
    asm += [f"f{n}:", " mov x18, x30"] + body(lines) + [" ret x18"]
for k in range(LEAVES):
    if f"leaf{k}:" not in asm:
        asm += [f"leaf{k}:"] + body(leaves[k])
asm += [" .section .rodata", " .p2align 3", " .globl table", "table:"] + [f" .quad f{n}" for n in range(count)] + [" .quad 0"]
(work / "blocks.c").write_text(HARNESS)
(work / "blocks.S").write_text("\n".join(asm) + "\n")
failed = 0
for name, faults, exact in (("", 0, 0), (", exact", 0, 1), (", with faults", 1, 1)):
    if faults and random_pairs:
        continue
    program = work / ("blocks-faults" if faults else "blocks")  # cache.py runs the first one again
    subprocess.run(["clang", "--target=aarch64-linux-gnu", f"-DSETS={SETS}", f"-DFAULTS={faults}", "-O1", "-ffreestanding", "-fno-builtin", "-nostdlib", "-static",
                    "-fuse-ld=lld", "-fno-pic", "-mgeneral-regs-only", work / "blocks.c", work / "blocks.S", "-o", program], check=True)
    results = []
    for command in (qemu, run):
        done = subprocess.run([*command, program], capture_output=True, text=True, env=os.environ | ({"A64_EXACT": "1"} if exact else {}))
        results.append([line.split() for line in done.stdout.splitlines()])
        if done.returncode or len(results[-1]) != count + 1:
            failed = 1
            print(f"{command[0]}: stopped with {done.returncode} in function {len(results[-1])} {done.stderr.strip()[-200:]}")
    bad = [n for n, (a, b) in enumerate(zip(*results)) if a != b and n < count]
    if bad:
        failed = 1
        n = min(bad, key=lambda n: len(functions[n]))
        print(f"function {n}:", *functions[n], sep="\n ")
        called = {int(w[4:]) for l in functions[n] for w in l.split() if w.startswith("leaf")}
        for k in sorted(called):
            print(f"leaf{k}:", *leaves[k], sep="\n ")
    print(f"{min(map(len, results)) - 1} random programs{name}, {len(bad)} different" + (f", {int(results[0][-1][0], 16)} faults" if faults and not failed else ""))
sys.exit(failed)
