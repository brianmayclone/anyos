// SPDX-License-Identifier: MIT
// PE32 CRT. Exit status identifies the failed check.
#include <stdint.h>
#define CRT(type) __declspec(dllimport) type __cdecl
typedef void (__cdecl *Handler)(const uint16_t *, const uint16_t *, const uint16_t *, unsigned, uintptr_t);
CRT(Handler) _set_invalid_parameter_handler(Handler);
CRT(int *) _errno(void);
CRT(double) _difftime64(int64_t, int64_t);
CRT(long *) __timezone(void);
CRT(long *) __dstbias(void);
CRT(int *) __daylight(void);
CRT(char **) __tzname(void);
CRT(void) _tzset(void);
CRT(double) nan(const char *);
CRT(float) nanf(const char *);
__declspec(dllimport) _Noreturn void __stdcall ExitProcess(unsigned);
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
int _fltused;

static unsigned failures;
static void __cdecl invalid(const uint16_t *expr, const uint16_t *fn, const uint16_t *file,
                            unsigned line, uintptr_t reserved) {
    CHECK(1, !expr && !fn && !file && !line && !reserved);
    ++failures;
}

static int utc(const char *name) {
    return name && name[0] == 'U' && name[1] == 'T' && name[2] == 'C' && !name[3];
}

void mainCRTStartup(void) {
    Handler previous = _set_invalid_parameter_handler(invalid);
    int *error = _errno();
    CHECK(2, error);
    *error = 71;
    int64_t a = INT64_C(0x100000001), b = INT64_C(0x200000003);
    CHECK(3, _difftime64(b, a) == 4294967298.0 && _difftime64(a, b) == -4294967298.0);
    CHECK(4, _difftime64(b, b) == 0.0 && !failures && *error == 71);
    CHECK(5, _difftime64(-1, a) == 0.0 && failures == 1 && *error == 22);
    *error = 0;
    CHECK(6, _difftime64(a, INT64_MIN) == 0.0 && failures == 2 && *error == 22);
    CHECK(7, _set_invalid_parameter_handler(previous) == invalid);

    long *zone = __timezone(), *bias = __dstbias();
    int *daylight = __daylight();
    char **names = __tzname();
    CHECK(8, zone && bias && zone != bias && daylight && names);
    CHECK(9, !*zone && !*bias && !*daylight && utc(names[0]) && utc(names[1]));
    *zone = 3600;
    *bias = -1800;
    *daylight = 1;
    names[0] = 0;
    CHECK(10, *__timezone() == 3600 && *__dstbias() == -1800 && *__daylight() == 1);
    CHECK(11, __tzname() == names && !names[0] && utc(names[1]));
    _tzset();
    CHECK(12, !*zone && !*bias && !*daylight && utc(names[0]) && utc(names[1]));

    // Test the exponent and quiet bit. An infinity or a signalling NaN fails.
    union { double x; uint64_t bits; } d = { nan("17") }, plain_d = { nan("") };
    union { float x; uint32_t bits; } f = { nanf("tag") }, plain_f = { nanf("") };
    CHECK(13, (d.bits >> 51 & 0xfff) == 0xfff && d.bits == plain_d.bits);
    CHECK(14, (f.bits >> 22 & 0x1ff) == 0x1ff && f.bits == plain_f.bits);
    ExitProcess(0);
}
