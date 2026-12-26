// SPDX-License-Identifier: MIT
// Division of 64-bit numbers on PE32. Clang calls these helpers of the Visual
// C++ runtime by name; they take their arguments like __stdcall functions.
#include <stdint.h>

static uint64_t divide(uint64_t n, uint64_t by, uint64_t *rest) {
    uint32_t high = (uint32_t)(n >> 32), low = (uint32_t)n, d = (uint32_t)by, first = 0;
    if (!(by >> 32)) { // Like the processor, zero raises an exception.
        __asm__("divl %2" : "=a"(first), "=d"(high) : "r"(d), "0"(high), "1"(0) : "cc");
        __asm__("divl %2" : "=a"(low), "=d"(high) : "r"(d), "0"(low), "1"(high) : "cc");
        *rest = high;
        return (uint64_t)first << 32 | low;
    }
    // The quotient has at most 32 bits.
    uint64_t left = high;
    uint32_t quotient = 0;
    for (int bit = 31; bit >= 0; --bit) {
        int carry = (int)(left >> 63);
        left = left << 1 | (low >> bit & 1);
        quotient <<= 1;
        if (carry || left >= by) {
            left -= by;
            quotient |= 1;
        }
    }
    *rest = left;
    return quotient;
}
uint64_t __stdcall unsigned_quotient(uint64_t n, uint64_t by) __asm__("__aulldiv");
uint64_t __stdcall unsigned_quotient(uint64_t n, uint64_t by) {
    uint64_t rest;
    return divide(n, by, &rest);
}
uint64_t __stdcall unsigned_rest(uint64_t n, uint64_t by) __asm__("__aullrem");
uint64_t __stdcall unsigned_rest(uint64_t n, uint64_t by) {
    uint64_t rest;
    divide(n, by, &rest);
    return rest;
}
