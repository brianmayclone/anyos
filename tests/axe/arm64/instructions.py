#!/usr/bin/env python3
"""Compare random data processing instructions with a reference.

instructions.py WORK A64.INC SEED COUNT OBJDUMP REFERENCE TRANSLATOR
A64.INC is dynarmic's decoder table. COUNT encodings are made per entry.
Each runs with several random register sets, all registers are compared.
They run alone and then in blocks of 24, where values stay in registers.
"""
from pathlib import Path
import random
import re
import shlex
import subprocess
import sys

work, table, seed, count, objdump, reference, translator = sys.argv[1:]
work, rng = Path(work), random.Random(int(seed))
HARNESS = r'''
typedef unsigned long u64;typedef unsigned u32;
static long sys(long n,long a,long b,long c){register long x8 asm("x8")=n,x0 asm("x0")=a,x1 asm("x1")=b,x2 asm("x2")=c;asm volatile("svc 0":"+r"(x0):"r"(x8),"r"(x1),"r"(x2):"memory");return x0;}
struct S{u64 v[64],x[28],nzcv,fpcr,fpsr,pad;}s;extern u32 stubs[],stubs_end[];void enter(struct S*,u32*);
static u64 q=88172645463325252ul;static u64 r(void){q^=q<<13;q^=q>>7;q^=q<<17;return q*0x2545F4914F6CDD1Dul;}
static u64 value(void){static const u64 d[]={0,1ul<<63,0x7ff0000000000000,0xfff0000000000000,0x7ff8000000000001,0x7ff0000000000001,1,0x3ff0000000000000,0xbff8000000000000,0x7fefffffffffffff,0x000fffffffffffff,0x43e0000000000000,0x41dfffffffc00000};
static const u32 f[]={0,1u<<31,0x7f800000,0xff800000,0x7fc00001,0x7f800001,0xffc12345,1,0x3f800000,0xbfc00000,0x7f7fffff,0x007fffff,0x4f000000,0x5f000000,0x40490fdb,0x3f000000};
u64 a=r();switch(a>>61){case 0:return d[a%13];case 1:case 2:return f[a%16]|(u64)f[a/16%16]<<32;case 3:return a&0xff;case 4:return (u64)(long)(int)(a&0xffff)-32768;default:return r();}}
static void line(u32 i,u64 h){char b[32];int k=0;for(int j=28;j>=0;j-=4)b[k++]="0123456789abcdef"[i>>j&15];b[k++]=' ';for(int j=60;j>=0;j-=4)b[k++]="0123456789abcdef"[h>>j&15];b[k++]='\n';sys(64,1,(long)b,k);}
void run(void){for(u32*p=stubs;p<stubs_end;p+=LENGTH+1){q=88172645463325252ul;u64 h=1;for(int n=0;n<24;n++){for(int i=0;i<64;i++)s.v[i]=value();for(int i=0;i<28;i++)s.x[i]=value();s.nzcv=r()&0xf0000000;s.fpcr=n<12?0:(r()&3)<<22|(n&4?1<<24:0)|(n&8?1<<25:0);s.fpsr=0;enter(&s,p);s.fpsr&=1<<27;for(u32 i=0;i<sizeof s/8;i++){h=(h^((u64*)&s)[i])*0x100000001b3ul;h^=h>>31;}}line((p-stubs)/(LENGTH+1),h);}sys(93,0,0,0);}
'''
asm = ['.arch armv8-a+crc+crypto', '.globl _start', '_start: bl run', '.globl enter', 'enter: stp x29,x30,[sp,#-96]!', ' stp x19,x20,[sp,#16]', ' stp x21,x22,[sp,#32]',
       ' stp x23,x24,[sp,#48]', ' stp x25,x26,[sp,#64]', ' stp x27,x28,[sp,#80]', ' mov x29,x0', ' mov x28,x1']
asm += [f' ldp q{i},q{i+1},[x29,#{i*16}]' for i in range(0, 32, 2)]
asm += [' add x0,x29,#512', ' ldp x1,x2,[x0,#224]', ' msr nzcv,x1', ' msr fpcr,x2', ' ldr x1,[x0,#240]', ' msr fpsr,x1']
asm += [f' ldp x{i},x{i+1},[x0,#{i*8}]' for i in range(2, 28, 2)] + [' ldp x0,x1,[x0]', ' blr x28']
asm += [f' stp q{i},q{i+1},[x29,#{i*16}]' for i in range(0, 32, 2)] + [' add x29,x29,#512'] + [f' stp x{i},x{i+1},[x29,#{i*8}]' for i in range(0, 28, 2)]
asm += [' mrs x1,nzcv', ' mrs x2,fpcr', ' mrs x3,fpsr', ' stp x1,x2,[x29,#224]', ' str x3,[x29,#240]', ' msr fpcr,xzr', ' ldp x19,x20,[sp,#16]',
        ' ldp x21,x22,[sp,#32]', ' ldp x23,x24,[sp,#48]', ' ldp x25,x26,[sp,#64]', ' ldp x27,x28,[sp,#80]', ' ldp x29,x30,[sp],#96', ' ret']

SKIP = re.compile(r'Load|Store|branch|Branch|System|Exception|Hint|PSTATE|Barrier|flag|SYS|Memory|Atomic|Pointer|tag', re.I)
section, words = '', {}
for text in Path(table).read_text().splitlines():
    if text.startswith('// '):
        section = text
    m = re.match(r'INST\((\w+),\s*"([^"]*)",\s*"([^"]{32})"', text)
    if not m or SKIP.search(section) or m[1] == 'UnallocatedEncoding':
        continue
    for _ in range(int(count)):
        word = int(''.join(c if c in '01' else rng.choice('01') for c in m[3]), 2)
        # x28 to x30 belong to the harness.
        if word & 31 not in (28, 29, 30):
            words[word] = m[1]
listed = list(words)
subprocess.run(['clang', '--target=aarch64-linux-gnu', '-c', '-x', 'assembler', '-', '-o', work / 'words.o'], check=True, text=True,
               input='.text\n' + ''.join(f'.inst {w}\n' for w in listed))
shown = subprocess.run([*shlex.split(objdump), '-d', work / 'words.o'], check=True, capture_output=True, text=True).stdout
names = {}
# Newer than what is tested here. Some disassemblers know them, others do not.
NEWER = r'^(addg|subg|irg|gmi|subps?|[su](min|max)\s+[wx]|(ctz|cnt|abs)\s+[wx]|(b?f\w+|[su]cvtf)\s.*\bh\d|(fcmla|fcadd|[su]cvtf|fcvtz[su])\s.*\.[48]h)'
for text in shown.splitlines():
    m = re.match(r'\s+[0-9a-f]+: ([0-9a-f]{8})\s+(.*)', text)
    if m and not re.search(r'unknown|undefined|\bw?sp\b|\badrp?\b|\bx30\b', m[2]) and not re.search(NEWER, m[2]):
        names[m[1]] = m[2].split('//')[0].replace('\t', ' ')
(work / 'instructions.c').write_text(HARNESS)
total, failed = 0, 0
for length in (1, 24):
    order = list(names)
    if length > 1:
        rng.shuffle(order)
        order = order[:len(order) // length * length]
    blocks = [order[i:i + length] for i in range(0, len(order), length)]
    code = asm + ['.globl stubs', 'stubs:'] + [''.join(f' .inst 0x{w}\n' for w in b) + ' ret' for b in blocks] + ['.globl stubs_end', 'stubs_end:']
    (work / 'instructions.S').write_text('\n'.join(code) + '\n')
    program = work / f'instructions{length}'
    subprocess.run(['clang', '--target=aarch64-linux-gnu', f'-DLENGTH={length}', '-O1', '-ffreestanding', '-fno-builtin', '-nostdlib', '-static',
                    '-fuse-ld=lld', '-fno-pic', '-mgeneral-regs-only', work / 'instructions.c', work / 'instructions.S', '-o', program], check=True)
    results = []
    for command in (reference, translator):
        done = subprocess.run([*shlex.split(command), program], capture_output=True, text=True)
        results.append([line.split()[1] for line in done.stdout.splitlines()])
        if done.returncode or len(results[-1]) != len(blocks):
            failed += 1
            at = len(results[-1])
            shown = '; '.join(names[w] for w in blocks[at]) if at < len(blocks) else ''
            print(f'{command}: stopped with {done.returncode} in [{shown}] {done.stderr.strip()[-200:]}')
    bad = [b for b, x, y in zip(blocks, *results) if x != y]
    failed += len(bad)
    kinds = {}
    for b in bad:
        kinds.setdefault(words[int(b[0], 16)] if length == 1 else 'block', []).append('; '.join(names[w] for w in b))
    for kind, examples in sorted(kinds.items()):
        print(f'{kind}: {len(examples)} different, e.g. {examples[0]}')
    print(f'{len(blocks)} x {length} instructions, {len(set(words[int(w, 16)] for w in order))} of the table, {len(bad)} different')
sys.exit(bool(failed))
