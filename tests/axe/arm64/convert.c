// Conversion of numbers to the integers of JavaScript (FJCVTZS): every
// exponent with several mantissas and both signs, result and flags.
typedef unsigned long u64;
static long sys(long n, long a, long b, long c) {
    register long x8 asm("x8") = n, x0 asm("x0") = a, x1 asm("x1") = b, x2 asm("x2") = c;
    asm volatile("svc 0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2) : "memory");
    return x0;
}
void _start(void) {
    static const u64 parts[] = {0, 1, 0x8000000000000, 0xfffffffffffff, 0xfffffffe00000, 0xffffffffc0000, 0x123456789abcd, 0x5555555555555};
    for (u64 e = 0; e < 2048; e++) {
        char line[16 * 17 + 1];
        int k = 0;
        for (int i = 0; i < 16; i++) {
            u64 bits = (u64)(i & 1) << 63 | e << 52 | parts[i / 2], result, flags;
            // Before that all flags are set.
            asm("msr nzcv, %3\n fmov d0, %2\n .inst 0x1e7e0000 // fjcvtzs w0, d0\n mov %0, x0\n mrs %1, nzcv"
                : "=&r"(result), "=&r"(flags) : "r"(bits), "r"(0xf0000000ul) : "x0", "v0", "cc");
            for (u64 v = result << 4 | flags >> 28, j = 0; j < 16; j++) line[k++] = "0123456789abcdef"[v >> (60 - 4 * j) & 15];
            line[k++] = ' ';
        }
        line[k++] = '\n';
        sys(64, 1, (long)line, k);
    }
    sys(93, 0, 0, 0);
}
