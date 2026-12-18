// SPDX-License-Identifier: MIT
// Both ABIs take signed 32-bit operands. Round the unsigned magnitude
// before applying the sign, including for INT_MIN and negative divisors.
#pragma once

static uint32_t muldiv_magnitude(int x) {
    return x < 0 ? 0u - (uint32_t)x : (uint32_t)x;
}

#ifdef _M_IX86
int WIN(MulDiv, 12) MulDiv(int a, int b, int divisor)
#else
EXPORT int MulDiv(int a, int b, int divisor)
#endif
{
    uint32_t d = muldiv_magnitude(divisor);
    uint64_t n = (uint64_t)muldiv_magnitude(a) * muldiv_magnitude(b) + d / 2;
    // This also catches division by zero before executing DIV.
    if ((uint32_t)(n >> 32) >= d)
        return -1;
#ifdef _M_IX86
    // A freestanding i386 PE has no compiler-provided 64-bit divide.
    uint32_t q, r;
    __asm__ volatile("divl %4" : "=a"(q), "=d"(r)
                     : "a"((uint32_t)n), "d"((uint32_t)(n >> 32)), "rm"(d) : "cc");
#else
    uint32_t q = (uint32_t)(n / d);
#endif
    int negative = (a < 0) ^ (b < 0) ^ (divisor < 0);
    if (q > 0x7fffffffu + (unsigned)negative)
        return -1;
    return (int)(negative ? 0u - q : q);
}
