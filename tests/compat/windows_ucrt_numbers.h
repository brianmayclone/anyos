// SPDX-License-Identifier: MIT
// Exercise the actual x64 import ABI. Floating point returns use XMM0.
#pragma once
int _fltused = 0;
IMPORT double pow(double, double);
IMPORT double floor(double);
IMPORT double ceil(double);
IMPORT double round(double);
IMPORT double log(double);
IMPORT double log10(double);
IMPORT double exp(double);
IMPORT double strtod(const char *, char **);
IMPORT double wcstod(const Unit *, Unit **);
IMPORT int rand_s(unsigned *);
IMPORT unsigned char SystemFunction036(void *, unsigned);

static int test_crt_numbers(void) {
    char *end;
    Unit *wide;
    *_errno() = 0;
    if (strtod(" -1.25e2!", &end) != -125 || *end != '!' ||
        strtod("0x1.8p-1", &end) != 0.75 || *end ||
        wcstod(L"-0.125+", &wide) != -0.125 || *wide != '+' ||
        strtod("1.00000000000000011102230246251565404236316680908203125", NULL) != 1 ||
        *_errno())
        return 2261;
    union { double x; uint64_t bits; } value;
    value.x = strtod("-0", NULL);
    if (value.bits != (UINT64_C(1) << 63))
        return 2262;
    value.x = strtod("1e9999", NULL);
    if (value.bits != UINT64_C(0x7ff0000000000000) || *_errno() != 34)
        return 2263;

    *_errno() = 0;
    if (pow(-2, 3) != -8 || pow(2, -3) != 0.125 || pow(9, 0.5) != 3 ||
        log(1) != 0 || log10(10) != 1 || exp(0) != 1 ||
        floor(-1.25) != -2 || ceil(-1.25) != -1 || round(-1.5) != -2 || *_errno())
        return 2264;
    value.x = pow(-2, 0.5);
    if (value.x == value.x || *_errno() != 33)
        return 2265;

    unsigned draws[4];
    if (rand_s(NULL) != 22 || *_errno() != 22 || SystemFunction036(NULL, 4))
        return 2266;
    for (unsigned i = 0; i < 4; ++i)
        if (rand_s(&draws[i]))
            return 2267;
    if (draws[0] == draws[1] && draws[1] == draws[2] && draws[2] == draws[3])
        return 2268;
    unsigned char bytes[302];
    for (unsigned i = 0; i < sizeof bytes; ++i)
        bytes[i] = 0;
    if (!SystemFunction036(bytes + 1, 300) || bytes[0] || bytes[301])
        return 2269;
    unsigned tail = 0;
    for (unsigned i = 257; i < 301; ++i)
        tail |= bytes[i];
    return tail ? 0 : 2270;
}
