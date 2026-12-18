// Linux i386 seccomp on the unmodified INT 0x80 number and argument words.
// Build with cc -m32 -nostdlib -static -fno-pie -fno-stack-protector -O2.
typedef unsigned U32;
struct insn { unsigned short op; unsigned char yes, no; U32 k; };
static int call(U32 nr, U32 a, U32 b, U32 c) {
    int r;
    __asm__ volatile ("int $0x80" : "=a"(r) : "a"(nr), "b"(a), "c"(b), "d"(c) : "memory", "cc");
    return r;
}
void _start(void) {
    static const struct insn code[] = {
        {0x20,0,0,4}, {0x15,1,0,0x40000003}, {0x06,0,0,0x80000000},
        {0x20,0,0,0}, {0x15,1,0,20}, {0x15,0,1,102},
        {0x06,0,0,0x5000d}, {0x06,0,0,0x7fff0000}
    };
    static const struct { unsigned short len; const struct insn *ptr; } prog = {8,code};
    static const char pass[] = "SECCOMP I386 PASS\n";
    int ok = !call(172, 38, 1, 0) && !call(354, 1, 0, (U32)&prog)
        && call(172, 21, 0, 0) == 2 && call(20,0,0,0) == -13
        && call(102,1,0,0) == -13;
    if (ok) call(4,1,(U32)pass,sizeof pass-1);
    call(1,!ok,0,0);
    __builtin_unreachable();
}
