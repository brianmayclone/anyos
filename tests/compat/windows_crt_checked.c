// SPDX-License-Identifier: MIT
// The CRT functions with checked arguments that Visual C++ 2015 programs import.
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API H __stdcall LoadLibraryA(const char *);
API void *__stdcall GetProcAddress(H, const char *);
API int __stdcall SetEnvironmentVariableA(const char *, const char *);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
static H crt;
int _fltused = 1;
#define GET(result, name, ...) result (__cdecl *name)(__VA_ARGS__) = GetProcAddress(crt, #name)
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
// Exercise the narrow UCRT entry point with the target ABI's va_list.
static int checked_print(char *out, size_t capacity, const char *format, ...) {
    GET(int, __stdio_common_vsprintf_s, uint64_t, char *, size_t, const char *, void *, va_list);
    CHECK(60, __stdio_common_vsprintf_s);
    va_list args;
    va_start(args, format);
    int result = __stdio_common_vsprintf_s(0, out, capacity, format, 0, args);
    va_end(args);
    return result;
}

static void general_format(void) {
    // At precision three, rounding 999.5 changes the notation.
    static const char expected[] = "2.5 0.0001 1e-05 1E+03 2.50 1e+01";
    char out[sizeof(expected) + 1];
    out[sizeof(expected) - 1] = out[sizeof(expected)] = '!';
    int n = checked_print(out, sizeof(expected), "%g %g %g %.*G %#.3g %.0g",
                          2.5, 0.0001, 0.00001, 3, 999.5, 2.5, 12.0);
    CHECK(61, n == (int)sizeof(expected) - 1);
    CHECK(62, !out[sizeof(expected) - 1] && same(out, expected) && out[sizeof(expected)] == '!');
    // Five bytes hold the digits and exponent, but leave no room for NUL.
    GET(int *, _errno, void);
    CHECK(63, _errno);
    int *error = _errno();
    CHECK(64, error);
    *error = 0;
    out[0] = out[5] = '!';
    CHECK(65, checked_print(out, 5, "%g", 0.00001) == -1);
    CHECK(66, !out[0] && out[5] == '!' && *error == 34);
}

static int checked_scan(const char *src, size_t count, const char *format, ...) {
    GET(int, __stdio_common_vsscanf, uint64_t, const char *, size_t, const char *, void *, va_list);
    CHECK(70, __stdio_common_vsscanf);
    va_list args;
    va_start(args, format);
    int result = __stdio_common_vsscanf(0, src, count, format, 0, args);
    va_end(args);
    return result;
}

static void bounded_numbers(void) {
    // The same digits give different values when the exponent is outside
    // the counted input or beyond the individual field width.
    static const char input[] = "16.0 -2.5e2";
    struct { float value; U guard; } single = {0, 0xa5a5a5a5};
    struct { double value; U guard; } real = {0, 0x5a5a5a5a};
    int used = -1;
    CHECK(71, checked_scan(input, 9, "%f %lf%n", &single.value, &real.value, &used) == 2);
    CHECK(72, single.value == 16.0f && real.value == -2.5 && used == 9);
    CHECK(73, checked_scan(input, sizeof(input) - 1, "%*f %lf%n", &real.value, &used) == 1);
    CHECK(74, real.value == -250.0 && used == 11);
    CHECK(75, checked_scan(input, sizeof(input) - 1, "%*f %4lf%n", &real.value, &used) == 1);
    CHECK(76, real.value == -2.5 && used == 9);
    CHECK(77, checked_scan("8.5 icon", 8, "%f %lf", &single.value, &real.value) == 1);
    CHECK(78, single.value == 8.5f && real.value == -2.5);
    CHECK(79, single.guard == 0xa5a5a5a5 && real.guard == 0x5a5a5a5a);
}

void start(void) {
    crt = LoadLibraryA("ucrtbase.dll");
    CHECK(1, crt);
    char text[64], *cursor = 0;
    size_t n = 9;
    int count = 9;
    W wide[16];
    GET(int, mbstowcs_s, size_t *, W *, size_t, const char *, size_t);
    GET(int, wcstombs_s, size_t *, char *, size_t, const W *, size_t);
    GET(char *, strtok_s, char *, const char *, char **);
    CHECK(2, mbstowcs_s && !mbstowcs_s(&n, wide, 16, "Zeus", SIZE_MAX) && n == 5 && wide[3] == 's' && !wide[4]);
    CHECK(3, mbstowcs_s(&n, wide, 3, "Zeus", 4) == 34 && !wide[0] && mbstowcs_s(&n, wide, 3, "Zeus", SIZE_MAX) == 80 && n == 3);
    CHECK(4, wcstombs_s && !wcstombs_s(&n, text, 16, L"Hades", 16) && n == 6 && same(text, "Hades"));
    char list[] = ",a;b,";
    CHECK(5, strtok_s && same(strtok_s(list, ",;", &cursor), "a") && same(strtok_s(0, ",;", &cursor), "b") && !strtok_s(0, ",;", &cursor));
    GET(int, _dupenv_s, char **, size_t *, const char *);
    char *copy = text;
    GET(int, _putenv_s, const char *, const char *);
    SetEnvironmentVariableA("WXE_CHECKED", "value");
    if (_putenv_s) _putenv_s("WXE_CHECKED", "value"); // the copy of the C runtime
    CHECK(11, _dupenv_s && !_dupenv_s(&copy, &n, "WXE_CHECKED") && n == 6 && same(copy, "value"));
    CHECK(12, !_dupenv_s(&copy, &n, "WXE_NOT_THERE") && !copy && !n);
    copy = text;
    CHECK(24, _dupenv_s(&copy, 0, 0) == 22 && !copy && _dupenv_s(0, &n, "PATH") == 22);
#ifdef _M_IX86
    GET(size_t, mbstowcs, W *, const char *, size_t);
    GET(int, wctomb_s, int *, char *, size_t, W);
    GET(int, _strupr_s, char *, size_t);
    GET(int, _wcsnicoll, const W *, const W *, size_t);
    GET(const W *, _wsetlocale, int, const W *);
    CHECK(6, mbstowcs && mbstowcs(0, "abc", 0) == 3 && mbstowcs(wide, "abc", 2) == 2);
    CHECK(7, wctomb_s && !wctomb_s(&count, text, 8, 'x') && count == 1 && *text == 'x' && wctomb_s(&count, text, 0, 'x') == 34);
    char upper[] = "aBc1";
    CHECK(8, _strupr_s && !_strupr_s(upper, 5) && same(upper, "ABC1") && _strupr_s(upper, 4) == 22 && !*upper);
    CHECK(9, _wcsnicoll && !_wcsnicoll(L"ABcd", L"abCx", 3) && _wcsnicoll(L"ABcd", L"abCx", 4) < 0);
    CHECK(10, _wsetlocale && _wsetlocale(0, 0)[0] == 'C' && !_wsetlocale(0, L"xx"));
    // Files
    typedef struct { U drive; W ino, mode, links, uid, gid, pad; U rdev; int size; int64_t accessed, modified, created; } Stat;
    Stat s;
    void *file = 0;
    GET(int, fopen_s, void **, const char *, const char *);
    GET(int, fputs, const char *, void *);
    GET(int, fclose, void *);
    GET(int, _stat64i32, const char *, Stat *);
    GET(int, _wstat64i32, const W *, Stat *);
    CHECK(13, fopen_s && fopen_s(&file, "c:/no/such/file", "r") == 2 && !file && fopen_s(0, "a", "r") == 22);
    CHECK(14, !fopen_s(&file, "c:/checked.txt", "wb") && file && fputs("12345", file) >= 0 && !fclose(file));
    CHECK(15, _stat64i32 && !_stat64i32("c:/checked.txt", &s) && s.size == 5 && s.mode & 0x8000 && s.modified > 1700000000);
    CHECK(16, _wstat64i32 && !_wstat64i32(L"c:/checked.txt", &s) && s.size == 5 && _stat64i32("c:/no", &s) == -1);
    // Time
    typedef struct { int64_t seconds; W milliseconds; int16_t zone, summer, pad; } Moment;
    Moment moment;
    const int64_t zero = 0;
    const int day[9] = {5, 4, 3, 2, 0, 126, 5, 1, 0}, wrong[9] = {5, 4, 3, 2, 12, 126, 5, 1, 0};
    GET(int, asctime_s, char *, size_t, const int *);
    GET(int, _ctime64_s, char *, size_t, const int64_t *);
    GET(int, _ftime64_s, Moment *);
    GET(int64_t, _time64, int64_t *);
    GET(int, _strtime_s, char *, size_t);
    GET(int, _wstrtime_s, W *, size_t);
    CHECK(17, asctime_s && !asctime_s(text, 26, day) && same(text, "Fri Jan  2 03:04:05 2026\n"));
    CHECK(18, asctime_s(text, 25, day) == 22 && asctime_s(text, 26, wrong) == 22 && !*text);
    CHECK(19, _ctime64_s && !_ctime64_s(text, 26, &zero) && text[24] == '\n' && same(text + 20, "1970\n"));
    CHECK(20, _ftime64_s && !_ftime64_s(&moment) && moment.milliseconds < 1000);
    const int64_t late = _time64(0) - moment.seconds;
    CHECK(21, late >= 0 && late < 5);
    CHECK(22, _strtime_s && !_strtime_s(text, 9) && text[2] == ':' && !text[8] && _strtime_s(text, 8) == 34);
    CHECK(23, _wstrtime_s && !_wstrtime_s(wide, 9) && wide[5] == ':' && !wide[8]);
    // Mathematics: argument and result in XMM0, no other register changes.
    static const struct { const char *name; double in, out; } calls[] = {
        {"_libm_sse2_sqrt_precise", 2.25, 1.5}, {"_libm_sse2_sin_precise", 0, 0}, {"_libm_sse2_cos_precise", 0, 1},
        {"_libm_sse2_tan_precise", 0, 0}, {"_libm_sse2_asin_precise", 0, 0}, {"_libm_sse2_acos_precise", 1, 0},
        {"_libm_sse2_atan_precise", 0, 0}};
    for (U i = 0; i < 7; ++i) {
        void *call = GetProcAddress(crt, calls[i].name);
        double value = calls[i].in, other = 7;
        CHECK(30 + i, call);
        __asm__ volatile("movsd %0, %%xmm0\n movsd %1, %%xmm5\n calll *%2\n movsd %%xmm0, %0\n movsd %%xmm5, %1"
                         : "+m"(value), "+m"(other) : "r"(call) : "xmm0", "xmm5", "memory");
        CHECK(40 + i, value == calls[i].out && other == 7);
    }
    GET(float, roundf, float);
    GET(double, _except1, int, int, double, double, U, U);
    GET(int *, _errno, void);
    CHECK(50, roundf && roundf(2.5f) == 3 && roundf(-2.5f) == -3);
    CHECK(51, _except1 && _except1(1, 0, -1, 4.5, 0x27f, 0) == 4.5);
    *_errno() = 0;
    CHECK(52, _except1(4, 0, 0, __builtin_inf(), 0x27f, 0) > 1e300 && *_errno() == 34);
#else
    (void)count;
#endif
    general_format();
    bounded_numbers();
    ExitProcess(0);
}
