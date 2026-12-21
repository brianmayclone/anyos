// SPDX-License-Identifier: MIT
// Exercise the actual x64 import ABI. Floating point returns use XMM0.
#pragma once
int _fltused = 0;
IMPORT void *_aligned_malloc(size_t, size_t);
IMPORT void _aligned_free(void *);
IMPORT double sin(double);
IMPORT double cos(double);
IMPORT double tan(double);
IMPORT double asin(double);
IMPORT double acos(double);
IMPORT double atan(double);
IMPORT double atan2(double, double);
IMPORT double fmod(double, double);
IMPORT float sinf(float);
IMPORT float atan2f(float, float);
IMPORT double pow(double, double);
IMPORT double floor(double);
IMPORT double ceil(double);
IMPORT float floorf(float);
IMPORT float truncf(float);
IMPORT int _fpclass(double);
IMPORT double cbrt(double);
IMPORT double sqrt(double);
IMPORT int _isnan(double);
IMPORT int _finite(double);
IMPORT short _dclass(double);
IMPORT short _dtest(const double *);
IMPORT float powf(float, float);
IMPORT short _fdclass(float);
IMPORT int _fdsign(float);
IMPORT double round(double);
IMPORT double log(double);
IMPORT double log2(double);
IMPORT float log2f(float);
IMPORT double exp2(double);
IMPORT float exp2f(float);
IMPORT double log10(double);
IMPORT double exp(double);
IMPORT int _strnicmp_l(const char *, const char *, size_t, const void *);
IMPORT double _strtod_l(const char *, char **, const void *);
IMPORT double atof(const char *);
IMPORT double strtod(const char *, char **);
IMPORT double wcstod(const Unit *, Unit **);
IMPORT int rand_s(unsigned *);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT unsigned char SystemFunction036(void *, unsigned);

static int test_crt_numbers(void) {
    int (*prefix)(const char *, const char *, size_t) = GetProcAddress(LoadLibraryA("msvcrt.dll"), "_strnicmp");
    if (!prefix || prefix("Map", "map2", 3) || prefix("Map", "map2", 4) >= 0 ||
        prefix("B", "a", 1) <= 0) return 2823;
    double (*parse_double)(const char *) = GetProcAddress(LoadLibraryA("msvcrt.dll"), "atof");
    if (!parse_double || parse_double("  -1.25e2px") != -125.0 || parse_double(".5") != 0.5 ||
        parse_double("invalid") != 0.0) return 2815;
    // A non-matching metadata key must not be interpreted as an ICC profile.
    char *suffix = NULL;
    if (_strnicmp_l("ICCProfile", "iccprofile", 10, NULL) ||
        _strnicmp_l("ICCProfile", "iccprefix", 10, NULL) <= 0 ||
        _strnicmp_l("Map", "map2", 3, NULL) ||
        _strtod_l("1.25e2px", &suffix, NULL) != 125.0 || !suffix || *suffix != 'p' ||
        atof("  -3.25") != -3.25) return 2824;
    // Exercise the heap API-set imports used by aligned C++ operator new.
    unsigned char *aligned = _aligned_malloc(129, 64);
    if (!aligned || ((uintptr_t)aligned & 63)) return 2293;
    aligned[128] = 1;
    _aligned_free(aligned);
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
    if (_finite(value.x) || value.bits != UINT64_C(0x7ff0000000000000) || *_errno() != 34)
        return 2263;

    *_errno() = 0;
    if (pow(-2, 3) != -8 || pow(2, -3) != 0.125 || pow(9, 0.5) != 3 ||
        log2(0.125) != -3 || log2f(1024.0f) != 10.0f ||
        exp2(9) != 512 || exp2f(-2.0f) != 0.25f ||
        log(1) != 0 || log10(10) != 1 || exp(0) != 1 ||
        floor(-1.25) != -2 || ceil(-1.25) != -1 || round(-1.5) != -2 || *_errno())
        return 2264;
    value.x = sin(-0.0);
    if (value.bits != (UINT64_C(1) << 63) || cos(0) != 1 || tan(0) != 0 ||
        asin(1) != 0x1.921fb54442d18p0 || acos(-1) != 0x1.921fb54442d18p1 ||
        atan(1) != 0x1.921fb54442d18p-1 || atan2(-0.0, -1) != -0x1.921fb54442d18p1 ||
        sinf(0.5f) != 0.47942555f || atan2f(1, -1) != 2.3561945f ||
        fmod(-7, 2) != -1 || fmod(0x1p1000, 3) != 1 || *_errno())
        return 2291;
    if (sin(1e100) > -0.380637731005027 || sin(1e100) < -0.380637731005030 ||
        cos(1e100) < 0.924724238751932 || cos(1e100) > 0.924724238751936 ||
        !_isnan(acos(1.25)) || *_errno() != 33)
        return 2292;
    *_errno() = 0;
    value.x = pow(-2, 0.5);
    if (value.x == value.x || *_errno() != 33)
        return 2265;

    union { uint32_t bits; float x; } single = {1};
    if (_fdclass(single.x) != -2 || _fdclass(1.0f) != -1 || _fdclass(-0.0f) ||
        _fdsign(-0.0f) != 0x8000 || _fdsign(0.0f) ||
        floorf(-0.125f) != -1 || floorf(3.75f) != 3 || !_fdsign(floorf(-0.0f)))
        return 2281;
    single.bits = 0xff800000u;
    if (_fdclass(single.x) != 1 || !_fdsign(single.x))
        return 2282;
    single.bits = 0x7fc00000u;
    if (_fdclass(single.x) != 2)
        return 2283;

    *_errno() = 0;
    if (_dclass(value.x) != 2 || _dclass(-0.0) != 0 || _dclass(2.0) != -1 ||
        powf(-3.0f, 3.0f) != -27.0f || powf(9.0f, 0.5f) != 3.0f) return 2286;
    if (_fpclass(-0.0) != 32 || _fpclass(0.0) != 64 || _fpclass(1.0) != 256 ||
        _fpclass(-1.0) != 8 || _fpclass(value.x) != 2 || !_fdsign(truncf(-0.5f)) ||
        truncf(-3.75f) != -3 || truncf(0x1p25f) != 0x1p25f || cbrt(-27.0) != -3 ||
        cbrt(0x1p1023) != 0x1p341) return 2293;
    value.bits = UINT64_C(0x7ff0000000000001);
    if (_fpclass(value.x) != 1) return 2294;
    value.bits = 1;
    if (_fpclass(value.x) != 128 || _fpclass(-value.x) != 16 ||
        cbrt(value.x) != 0x1p-358) return 2295;
    if (_dclass(value.x) != -2 || _dtest(&value.x) != -2 || !_finite(value.x)) return 2287;
    value.bits = UINT64_C(0x7ff0000000000000);
    if (_dclass(value.x) != 1 || _fpclass(value.x) != 512 || _fpclass(-value.x) != 4) return 2288;
    if (!_finite(-0.0) || !_finite(0.5) || _finite(value.x) || _finite(single.x))
        return 2285;
    if (sqrt(2.25) != 1.5 || _isnan(0) || _isnan(1.0) ||
        !_isnan(sqrt(-1.0)) || *_errno() != 33)
        return 2284;
    *_errno() = 0;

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
    if (!tail) return 2270;
    uintptr_t module = LoadLibraryA("bcryptprimitives.dll");
    int (*prng)(void *, uintptr_t) = GetProcAddress(module, "ProcessPrng");
    if (!module || !prng || !prng(NULL, 0) || prng(NULL, (uintptr_t)1 << 32) ||
        prng((void *)(UINTPTR_MAX - 8), 32))
        return 2269;
    for (unsigned i = 1; i < 301; ++i)
        bytes[i] = 0;
    if (!prng(bytes + 1, 300) || bytes[0] || bytes[301])
        return 2269;
    tail = 0;
    for (unsigned i = 257; i < 301; ++i)
        tail |= bytes[i];
    return tail ? 0 : 2270;
}
