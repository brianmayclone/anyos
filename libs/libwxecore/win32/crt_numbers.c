// SPDX-License-Identifier: MIT
// C runtime of PE32 and PE32+: exponents, remainders, the rounding mode and
// numbers as wide text.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
DISPATCH_IMPORT int *_errno(void);
char *_ltoa(long, char *, int);

CRT int64_t llabs(int64_t value) { return value < 0 ? (int64_t)(0 - (uint64_t)value) : value; }

CRT u16 *_ltow(long value, u16 *out, int base) {
    char text[34];
    int n = 0;
    _ltoa(value, text, base);
    do out[n] = (uint8_t)text[n];
    while (text[n++]);
    return out;
}

// The binary exponent, also of numbers too small for the usual form.
CRT int ilogb(double x) {
    union { double x; uint64_t bits; } n = {x};
    const u32 high = (u32)(n.bits >> 32) & 0x7fffffff, low = (u32)n.bits;
    if (high >= 0x7ff00000 || !(high | low)) {
        *_errno() = 33; // EDOM
        return high >= 0x7ff00000 && !(high & 0xfffff) && !low ? INT32_MAX // infinite
             : high ? INT32_MAX : -INT32_MAX - 1;                          // FP_ILOGBNAN, FP_ILOGB0
    }
    if (high >> 20) return (int)(high >> 20) - 1023;
    return high ? -1011 - __builtin_clz(high) : -1043 - __builtin_clz(low);
}
CRT int ilogbf(float x) { return ilogb(x); }

CRT float remainderf(float x, float y) {
    if (x != x || y != y) return x + y;
    if (__builtin_isinf(x) || y == 0) {
        *_errno() = 33;
        return __builtin_nanf("");
    }
    float out;
    u16 state;
    __asm__ volatile("flds %3; flds %2; 1: fprem1; fnstsw %%ax; testb $4, %%ah; jnz 1b; fstp %%st(1); fstps %0"
                     : "=m"(out), "=&a"(state) : "m"(x), "m"(y) : "st", "st(1)", "cc");
    return out;
}

// FE_DOWNWARD is 0x100, FE_UPWARD 0x200 and FE_TOWARDZERO 0x300, in the order
// of the control words of the processor.
CRT int fegetround(void) {
    u32 state;
    __asm__ volatile("stmxcsr %0" : "=m"(state));
    return (int)((state >> 13 & 3) << 8);
}
CRT int fesetround(int mode) {
    if (mode & ~0x300) return 1;
    u32 state;
    u16 control;
    __asm__ volatile("stmxcsr %0; fnstcw %1" : "=m"(state), "=m"(control));
    state = (state & ~0x6000u) | (u32)mode << 5;
    control = (u16)((control & ~0xc00) | mode << 2);
    __asm__ volatile("ldmxcsr %0; fldcw %1" : : "m"(state), "m"(control));
    return 0;
}

#ifdef _M_IX86
// The Microsoft CRT ignores the tag and returns a quiet NaN.
CRT double nan(const char *tag) {
    (void)tag;
    return __builtin_nan("");
}
CRT float nanf(const char *tag) {
    (void)tag;
    return __builtin_nanf("");
}

// The PE32 CRT uses 53-bit precision, unlike the x87 hardware reset.
CRT void _fpreset(void) {
    const u16 control = 0x027f;
    const u32 vector = 0x1f80;
    __asm__ volatile("fninit; fldcw %0; ldmxcsr %1" : : "m"(control), "m"(vector));
}
#endif
