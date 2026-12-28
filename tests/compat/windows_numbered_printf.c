// SPDX-License-Identifier: MIT
// printf with arguments named by their number, and rounding functions of the
// C runtime. The exit code is the line of the failed check. PE32+.
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <float.h>
#define API __declspec(dllimport)
API void ExitProcess(unsigned);
API int *_errno(void);
API int __stdio_common_vsprintf_p(uint64_t, char *, size_t, const char *, void *, va_list);
API int __stdio_common_vswprintf_p(uint64_t, wchar_t *, size_t, const wchar_t *, void *, va_list);
API int64_t llround(double);
API double remainder(double, double), log2l(double);
API float rintf(float);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
int _fltused;

static char out[64];
static int text(uint64_t options, size_t size, const char *format, ...) {
    va_list args;
    va_start(args, format);
    *_errno() = 0;
    int n = __stdio_common_vsprintf_p(options, size ? out : NULL, size, format, NULL, args);
    va_end(args);
    return n;
}
static int wide(wchar_t *to, size_t size, const wchar_t *format, ...) {
    va_list args;
    va_start(args, format);
    int n = __stdio_common_vswprintf_p(0, to, size, format, NULL, args);
    va_end(args);
    return n;
}
static int is(const char *want) {
    int i = 0;
    while (want[i] && want[i] == out[i]) ++i;
    return want[i] == out[i];
}
void start(void) {
    CHECK(text(0, 64, "%2$s, %1$s", "world", "hello") == 12 && is("hello, world"));
    CHECK(text(0, 64, "%2$d%%%1$d %2$04x", 7, 42) == 9 && is("42%7 002a"));
    CHECK(text(0, 64, "[%3$*1$d|%3$-*1$d|%4$.*2$f]", 5, 2, 42, 2.5) == 18 && is("[   42|42   |2.50]"));
    CHECK(text(0, 64, "%1$lld %2$c %3$g", 1ll << 40, 'x', .25) == 20 && is("1099511627776 x 0.25"));
    // The same functions with arguments in their order
    CHECK(text(0, 64, "%s %*d %05d", "a", 3, 1, 42) == 11 && is("a   1 00042"));
    CHECK(text(0, 64, "nothing") == 7 && is("nothing"));
    // Without room: the length on request (_vscprintf_p), or a cut text
    CHECK(text(2, 0, "%2$s%1$s", "abc", "de") == 5);
    CHECK(text(0, 4, "%2$s%1$s", "abc", "de") == -1 && is("dea"));
    // Both ways in one format, and numbers that do not exist
    CHECK(text(0, 64, "%1$d %d", 1, 2) == -1 && *_errno() == 22);
    CHECK(text(0, 64, "%d %1$d", 1, 2) == -1 && *_errno() == 22);
    CHECK(text(0, 64, "%0$d", 1) == -1 && text(0, 64, "%101$d", 1) == -1 && text(0, 64, "%1$*d", 1, 2) == -1);
    wchar_t to[16];
    CHECK(wide(to, 16, L"%2$d-%1$d", 3, 4) == 3 && to[0] == '4' && to[2] == '3' && !to[3]);

    CHECK(llround(2.5) == 3 && llround(-2.5) == -3 && llround(0x1p40 + .5) == (1ll << 40) + 1);
    *_errno() = 0;
    CHECK(llround(0x1p63) == INT64_MIN && *_errno() == 33);
    CHECK(remainder(5, 3) == -1 && remainder(4, 3) == 1 && remainder(-5, 3) == 1);
    CHECK(remainder(5, 2) == 1 && remainder(7, 2) == -1 && remainder(3, -2) == -1); // the even quotient
    CHECK(remainder(DBL_MAX, DBL_MAX) == 0 && remainder(3 * 0x1p-1074, 2 * 0x1p-1074) == -0x1p-1074);
    double none = remainder(1, 0);
    CHECK(none != none && __builtin_signbit(remainder(-4, 2)));
    CHECK(rintf(2.5f) == 2 && rintf(3.5f) == 4 && rintf(-.5f) == 0 && log2l(8) == 3);
    ExitProcess(0);
}
