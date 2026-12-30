// SPDX-License-Identifier: MIT
// Exponents, remainders, the rounding mode, wide numbers and short times of the universal
// C runtime, and system libraries whose features WXE does not have. Programs
// must still load, and learn from the call itself. The exit code names the
// failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define CRT(type) __declspec(dllimport) type __cdecl
#define API(type) __declspec(dllimport) type __stdcall
CRT(int) ilogb(double);
CRT(int) ilogbf(float);
CRT(float) remainderf(float, float);
CRT(int) fegetround(void);
CRT(void) _fpreset(void);
CRT(int) fesetround(int);
CRT(double) nearbyint(double);
CRT(int64_t) llabs(int64_t);
CRT(W *) _ltow(long, W *, int);
CRT(int) _time32(int *);
CRT(int64_t) _time64(int64_t *);
CRT(int *) _localtime32(const int *);
CRT(int *) _gmtime32(const int *);
CRT(int) _mktime32(int *);
CRT(double) _difftime32(int, int);
CRT(int) _crt_at_quick_exit(int(__cdecl *)(void));
CRT(void) quick_exit(int);
API(int) MFCreateSourceReaderFromURL(const W *, void *, void **);
API(int) MFPCreateMediaPlayer(const W *, int, U, void *, void *, void **);
API(int) MFStartup(U, U);
API(int) MFShutdown(void);
API(int) MFCreateAttributes(void **, U);
API(int) MFCreateMediaType(void **);
API(U) OleUIInsertObjectW(void *);
__declspec(dllimport) _Noreturn void __stdcall ExitProcess(U);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
int _fltused;

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int __cdecl last(void) { ExitProcess(0); }

void mainCRTStartup(void) {
    volatile double zero = 0, tiny = 0x1p-1074, small = 0x1p-1030, half = 2.5;
    W text[40];
    void *out = &out;
    CHECK(1, ilogb(8) == 3 && ilogb(-9.5) == 3 && ilogb(0.75) == -1 && ilogbf(0x1p-140f) == -140);
    CHECK(2, ilogb(tiny) == -1074 && ilogb(small) == -1030 && ilogb(tiny * 3) == -1073);
    CHECK(3, ilogb(zero) == -INT32_MAX - 1 && ilogb(1 / zero) == INT32_MAX);
    CHECK(4, remainderf(5, 3) == -1 && remainderf(-7, 2) == 1 && remainderf(1e30f, 1) == 0);
    CHECK(5, remainderf(1, 0) != remainderf(1, 0));
    CHECK(6, fegetround() == 0 && nearbyint(half) == 2);
    CHECK(7, !fesetround(0x200) && fegetround() == 0x200 && nearbyint(half) == 3); // FE_UPWARD
    CHECK(8, !fesetround(0x100) && fegetround() == 0x100 && nearbyint(-half) == -3); // FE_DOWNWARD
    CHECK(9, fesetround(5) && !fesetround(0) && nearbyint(-half) == -2);
    CHECK(40, !fesetround(0x300));
    _fpreset();
    U mxcsr;
    unsigned short control, status;
    __asm__ volatile("stmxcsr %0; fnstcw %1; fnstsw %2" : "=m"(mxcsr), "=m"(control), "=m"(status));
    CHECK(41, mxcsr == 0x1f80 && !status);
#ifdef _M_IX86
    CHECK(42, control == 0x027f);
#else
    CHECK(42, control == 0x037f);
#endif
    CHECK(10, llabs(-5000000000) == 5000000000);
    CHECK(11, same(_ltow(-1234, text, 10), L"-1234") && same(_ltow(255, text, 16), L"ff"));
    // Check WXE's unsupported Media Foundation calls independently of playback.
    const int not_impl = (int)0x80004001, pointer = (int)0x80004003;
    CHECK(22, MFStartup(0x00020070, 0) == not_impl);
    CHECK(23, MFCreateAttributes(&out, 4) == not_impl && !out);
    CHECK(24, MFCreateAttributes(0, 4) == pointer && MFCreateMediaType(0) == pointer);
    out = &out;
    CHECK(12, MFCreateSourceReaderFromURL(L"a.mp4", 0, &out) == not_impl && !out);
    CHECK(25, MFCreateSourceReaderFromURL(L"a.mp4", 0, 0) == pointer);
    out = &out;
    CHECK(13, MFPCreateMediaPlayer(L"a.mp4", 0, 0, 0, 0, &out) == not_impl && !out);
    CHECK(26, MFPCreateMediaPlayer(0, 0, 0, 0, 0, 0) == not_impl);
    out = &out;
    CHECK(14, MFCreateMediaType(&out) == not_impl && !out);
    CHECK(27, MFShutdown() == 0);
    CHECK(15, OleUIInsertObjectW(0) == 101 && OleUIInsertObjectW(text) != 1);
    int now = 0, day = 86400 * 366, parts[9], *t = _gmtime32(&day); // 2 January 1971
    CHECK(18, t && t[3] == 2 && !t[4] && t[5] == 71 && _difftime32(day, 86400) == 86400. * 365);
    CHECK(19, _time32(&now) == now && _time64(0) - now >= 0 && _time64(0) - now < 60);
    CHECK(20, (t = _localtime32(&now)) != 0);
    for (int i = 0; i < 9; ++i) parts[i] = t[i];
    CHECK(21, _mktime32(parts) == now);
    CHECK(16, !_crt_at_quick_exit(last));
    quick_exit(17);
}
