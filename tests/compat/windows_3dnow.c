// SPDX-License-Identifier: MIT
// 3DNow! instructions on a processor without them. PE32 and PE32+.
typedef unsigned U;
typedef unsigned long long Q;
typedef void *Handle;
#define API __declspec(dllimport) __stdcall
void API ExitProcess(U);
U API GetTickCount(void);
int API IsProcessorFeaturePresent(U);
int API WriteFile(void *, const void *, U, U *, void *);
Handle API GetStdHandle(U);
int _fltused = 1;

typedef union { float f[2]; U u[2]; Q q; } V;
static V a = {{3.0f, -4.0f}}, b = {{0.5f, 8.0f}}, r[8];

static void check(int ok, U code) {
    if (!ok) ExitProcess(code);
}
static void report(U ms) {
    char text[] = "3DNOW ms=00000\r\n";
    for (int i = 13; ms && i > 8; --i, ms /= 10) text[i] = (char)('0' + ms % 10);
    U n;
    WriteFile(GetStdHandle(~0u - 10), text, sizeof text - 1, &n, 0);
}

void mainCRTStartup(void) {
    double x87 = 0;
    // LLVM encodes RIP-relative operands of these instructions one byte off,
    // so memory operands use a register here.
    // Registers and memory, with MMX moves in between, then x87 again.
    __asm__ volatile(
        "movq %[a], %%mm0\n movq %[b], %%mm1\n"
        "movq %%mm0, %%mm2\n pfadd %%mm1, %%mm2\n movq %%mm2, %[r0]\n"
        "movq %%mm0, %%mm3\n pfmul (%[p]), %%mm3\n movq %%mm3, %[r1]\n"
        "pfrcp %%mm1, %%mm4\n movq %%mm4, %[r2]\n"
        "movq %%mm0, %%mm5\n pfacc %%mm1, %%mm5\n movq %%mm5, %[r3]\n"
        "pswapd %%mm0, %%mm6\n movq %%mm6, %[r4]\n"
        "pf2id %%mm0, %%mm7\n movq %%mm7, %[r5]\n"
        "pi2fd %%mm7, %%mm7\n movq %%mm7, %[r6]\n"
        "femms\n fld1\n fld1\n faddp\n fstpl %[x]\n"
        : [r0] "=m"(r[0]), [r1] "=m"(r[1]), [r2] "=m"(r[2]), [r3] "=m"(r[3]), [r4] "=m"(r[4]),
          [r5] "=m"(r[5]), [r6] "=m"(r[6]), [x] "=m"(x87)
        : [a] "m"(a), [b] "m"(b), [p] "r"(&b)
        : "mm0", "mm1", "mm2", "mm3", "mm4", "mm5", "mm6", "mm7", "st", "st(1)");
    check(r[0].f[0] == 3.5f && r[0].f[1] == 4.0f, 1);
    check(r[1].f[0] == 1.5f && r[1].f[1] == -32.0f, 2);
    check(r[2].f[0] == 2.0f && r[2].f[1] == 2.0f, 3);
    check(r[3].f[0] == -1.0f && r[3].f[1] == 8.5f, 4);
    check(r[4].f[0] == -4.0f && r[4].f[1] == 3.0f, 5);
    check(r[5].u[0] == 3 && r[5].u[1] == (U)-4, 6);
    check(r[6].f[0] == 3.0f && r[6].f[1] == -4.0f, 7);
    check(x87 == 2.0, 8);

    // SSE registers must survive the exception, and so must a preemption.
    V sum = {{0, 0}}, one = {{1.0f, 2.0f}};
    float sse[4] = {1, 2, 3, 4}, after[4] = {0};
    U start = GetTickCount();
    __asm__ volatile("movups %[s], %%xmm5\n movq %[z], %%mm0\n" ::[s] "m"(sse), [z] "m"(sum) : "xmm5", "mm0");
    for (U i = 0; i < 200000; ++i) __asm__ volatile("pfadd (%[o]), %%mm0\n" ::[o] "r"(&one), "m"(one) : "mm0");
    __asm__ volatile("movq %%mm0, %[z]\n femms\n movups %%xmm5, %[t]\n" : [z] "=m"(sum), [t] "=m"(after)::"mm0", "xmm5");
    report(GetTickCount() - start);
    check(sum.f[0] == 200000.0f && sum.f[1] == 400000.0f, 9);
    check(after[0] == 1 && after[1] == 2 && after[2] == 3 && after[3] == 4, 10);
    // The processor still tells the truth: PF_3DNOW_INSTRUCTIONS_AVAILABLE.
    check(!IsProcessorFeaturePresent(7), 11);
    ExitProcess(0);
}
