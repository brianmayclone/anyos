// SPDX-License-Identifier: MIT
// What the runtime of .NET 8 needs from Windows and the universal CRT.
// Needs no input. The exit code is the line of the first failed check.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
#define API(type) __declspec(dllimport) type __stdcall
#define CRT(type) __declspec(dllimport) type __cdecl
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(uint64_t) GetEnabledXStateFeatures(void);
API(int) InitializeContext(void *, U, void **, U *);
API(int) SetXStateFeaturesMask(void *, uint64_t);
API(void *) LocateXStateFeature(void *, U, U *);
API(int) CopyContext(void *, U, void *);
API(int) FindNLSStringEx(const W *, U, const W *, int, const W *, int, int *, const void *, const void *, intptr_t);
API(int) FindStringOrdinal(U, const W *, int, const W *, int, int);
API(int) GetSystemTimes(unsigned long long *, unsigned long long *, unsigned long long *);
API(int) GetThreadIOPendingFlag(intptr_t, int *);
API(int) CancelSynchronousIo(intptr_t);
API(int) K32EnumProcessModulesEx(intptr_t, void **, U, U *, U);
API(void *) GetModuleHandleW(const W *);
API(W) GetActiveProcessorGroupCount(void);
CRT(int) _wremove(const W *);
CRT(int) _wrename(const W *, const W *);
CRT(int) iswascii(W);
CRT(int) iswupper(W);
CRT(int) _wcserror_s(W *, size_t, int);
CRT(size_t) __strncnt(const char *, size_t);
CRT(double) acosh(double);
CRT(double) asinh(double);
CRT(double) atanh(double);
CRT(double) fma(double, double, double);
CRT(float) cbrtf(float);
CRT(int) _flushall(void);
int _fltused;
#ifdef _WIN64
enum { ARCH = 0x100000, FLAGS = 48, REGISTER = 248, SIZE = 1232 }; // RIP
#else
enum { ARCH = 0x10000, FLAGS = 0, REGISTER = 184, SIZE = 716 }; // EIP
// Arguments and result are in XMM registers.
__declspec(dllimport) void __libm_sse2_atan2(void);
__declspec(dllimport) void __libm_sse2_sin(void);
static double call(void (*f)(void), double x, double y) {
    register double a __asm__("xmm0") = x, b __asm__("xmm1") = y;
    __asm__ volatile("call *%2" : "+x"(a), "+x"(b) : "r"(f) : "eax", "ecx", "edx", "memory", "cc");
    return a;
}
#endif
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int near(double a, double b) { return a - b < 1e-14 && b - a < 1e-14; }
static __declspec(align(16)) uint8_t first[8192], second[8192];
static void contexts(U extra) {
    const U flags = ARCH | 3 | extra;
    void *a = 0, *b = 0;
    U n = 0, m;
    CHECK(!InitializeContext(0, flags, 0, &n) && GetLastError() == 122 && n >= SIZE && n < sizeof first);
    m = n;
    CHECK(InitializeContext(first, flags, &a, &n) && InitializeContext(second, flags, &b, &m));
    CHECK(*(U *)((uint8_t *)a + FLAGS) == flags);
    *(size_t *)((uint8_t *)a + REGISTER) = 0x1234567;
    CHECK(CopyContext(b, flags, a) && *(size_t *)((uint8_t *)b + REGISTER) == 0x1234567);
    CHECK(SetXStateFeaturesMask(a, 3) && LocateXStateFeature(a, 1, &m) && m >= 128);
    CHECK(!SetXStateFeaturesMask(a, 1ull << 62) && GetLastError() == 87);
}
void start(void) {
    W text[64];
    U size = 0;
    volatile double tiny = 1.0 / (1 << 30), one = 1;
    CHECK((GetEnabledXStateFeatures() & 3) == 3 && GetActiveProcessorGroupCount() == 1);
    contexts(0);
    contexts(0x40);
    static void *modules[64];
    CHECK(K32EnumProcessModulesEx(-1, modules, sizeof modules, &size, 3));
    CHECK(size >= sizeof(void *) && size % sizeof(void *) == 0);
    CHECK(modules[0] == GetModuleHandleW(0) && !K32EnumProcessModulesEx(-1, modules, 0, &size, 4) && GetLastError() == 87);
    CHECK(!K32EnumProcessModulesEx(0, modules, sizeof modules, &size, 1) && !K32EnumProcessModulesEx(0, modules, sizeof modules, &size, sizeof(void *) == 4 ? 2 : 1));
    // The runtime of .NET asks for the load of the computer.
    unsigned long long idle = 0, kernel = 0, user = 0;
    int pending = 1;
    CHECK(GetSystemTimes(&idle, &kernel, &user) && kernel >= idle && kernel + user > 0 && GetSystemTimes(0, 0, 0));
    CHECK(GetThreadIOPendingFlag(-2, &pending) && !pending);
    CHECK(!CancelSynchronousIo(-2) && GetLastError() == 1168);
    int found = 0; // from the start, at the end, without case
    CHECK(FindNLSStringEx(L"de-DE", 0x400000, L"one two two", -1, L"two", -1, &found, 0, 0, 0) == 4 && found == 3);
    CHECK(FindNLSStringEx(L"", 0x200000, L"one two two", -1, L"two", 3, 0, 0, 0, 0) == 8);
    CHECK(FindNLSStringEx(L"", 0x200000, L"one two", 7, L"one", 3, 0, 0, 0, 0) == -1);
    CHECK(FindStringOrdinal(0x400000, L"One Two", -1, L"two", -1, 1) == 4);
    CHECK(_wremove(L"C:\\no such file") == -1 && _wrename(L"C:\\no such file", L"C:\\other") == -1);
    CHECK(iswascii('a') && !iswascii(0xe4) && iswupper('A') && !iswupper('a'));
    CHECK(!_wcserror_s(text, 64, 2) && *text && __strncnt("abc", 2) == 2 && __strncnt("abc", 9) == 3);
    CHECK(_flushall() >= 0);
    CHECK(near(asinh(one), 0.881373587019543025) && near(acosh(one + 1), 1.31695789692481671));
    CHECK(near(atanh(one / 2), 0.549306144334054846) && cbrtf((float)(one * 27)) == 3);
    // A sum with one rounding keeps the part that the product alone loses.
    CHECK(fma(1 + tiny, 1 + tiny, -(1 + 2 * tiny)) == tiny * tiny);
#ifndef _WIN64
    CHECK(near(call(__libm_sse2_atan2, one, one), 0.785398163397448310));
    CHECK(near(call(__libm_sse2_sin, one, 0), 0.841470984807896507));
#endif
    ExitProcess(0);
}
