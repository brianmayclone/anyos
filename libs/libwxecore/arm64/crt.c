// SPDX-License-Identifier: MIT
// Scalar replacements for x86 NASM/SSE leaves. The same allocation services
// back both CRTs, so a pointer may cross their DLL boundary.
#include <stdint.h>
#include <stddef.h>

__declspec(dllimport) void *WxeRawAlloc(size_t);
__declspec(dllimport) void *WxeRawRealloc(void *, size_t);
__declspec(dllimport) size_t WxeRawSize(void *);
__declspec(dllimport) int WxeRawFree(void *);

int *_errno(void) {
    unsigned char *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return (int *)(teb + 0x1ff0);
}


void *memmove(void *dst, const void *src, size_t n) {
    unsigned char *d = dst;
    const unsigned char *s = src;
    if ((uintptr_t)d - (uintptr_t)s < n) {
        while (n) { --n; d[n] = s[n]; }
    } else {
        for (size_t i = 0; i < n; i++) d[i] = s[i];
    }
    return dst;
}
void *memcpy(void *d, const void *s, size_t n) { return memmove(d, s, n); }
void *memset(void *dst, int c, size_t n) {
    unsigned char *d = dst;
    for (size_t i = 0; i < n; i++) d[i] = (unsigned char)c;
    return dst;
}
int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *p = a, *q = b;
    for (size_t i = 0; i < n; i++) if (p[i] != q[i]) return p[i] - q[i];
    return 0;
}
void *memchr(const void *src, int c, size_t n) {
    const unsigned char *p = src;
    for (size_t i = 0; i < n; i++) if (p[i] == (unsigned char)c) return (void *)(p + i);
    return NULL;
}
size_t strlen(const char *s) { size_t n = 0; while (s[n]) n++; return n; }
size_t wcslen(const uint16_t *s) { size_t n = 0; while (s[n]) n++; return n; }
char *strcpy(char *d, const char *s) { char *p = d; while ((*p++ = *s++)) {} return d; }
int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) { a++; b++; }
    return (unsigned char)*a - (unsigned char)*b;
}
int strncmp(const char *a, const char *b, size_t n) {
    while (n && *a && *a == *b) { a++; b++; n--; }
    return n ? (unsigned char)*a - (unsigned char)*b : 0;
}
void *malloc(size_t n) {
    void *p = WxeRawAlloc(n);
    if (!p) *_errno() = 12;
    return p;
}
void free(void *p) { if (p) WxeRawFree(p); }
void *realloc(void *ptr, size_t n) {
    if (ptr && !n) { free(ptr); return NULL; }
    void *p = WxeRawRealloc(ptr, n);
    if (!p) *_errno() = 12;
    return p;
}
void *calloc(size_t count, size_t width) {
    if (width && count > SIZE_MAX / width) { *_errno() = 12; return NULL; }
    void *p = malloc(count * width);
    return p ? memset(p, 0, count * width) : NULL;
}
size_t _msize(void *p) { return WxeRawSize(p); }

// As in win32/runtime.c the starting thread owns the join handle. ARM64
// CreateThread already installs a zeroed TEB and invokes thread attach.
// Both returning from the entry and ExitThread release CRT state via FLS
// and run DLL detach callbacks. No second stack or startup allocation.
typedef unsigned (*ThreadProc)(void *);
__declspec(dllimport) uintptr_t CreateThread(const void *, size_t, ThreadProc, void *, unsigned, unsigned *);
__declspec(dllimport) __declspec(noreturn) void ExitThread(unsigned);
__declspec(dllimport) unsigned GetLastError(void);
__declspec(dllimport) void SetLastError(unsigned);
unsigned long *__doserrno(void);

uintptr_t _beginthreadex(void *security, unsigned stack, ThreadProc entry, void *arg,
                         unsigned flags, unsigned *tid) {
    uintptr_t handle = CreateThread(security, stack, entry, arg, flags, tid);
    if (!handle) {
        unsigned error = GetLastError();
        *__doserrno() = error;
        *_errno() = error == 8 ? 11 : 22; // EAGAIN for exhausted resources, otherwise EINVAL
        SetLastError(error); // __doserrno can allocate the thread's FLS state
    }
    return handle;
}

__declspec(noreturn) void _endthreadex(unsigned status) { ExitThread(status); }

__declspec(dllimport) unsigned GetCurrentProcessId(void);
int _getpid(void) { return (int)GetCurrentProcessId(); }

typedef union { uint64_t bits; double value; } Number;
double frexp(double, int *);
double ldexp(double x, int n) {
    if (!x || !__builtin_isfinite(x)) return x;
    // Keep the last multiplication as the only possible subnormal rounding.
    if (n > 1023) {
        x *= 0x1p1023;
        n -= 1023;
        if (n > 1023) {
            x *= 0x1p1023;
            n -= 1023;
            if (n > 1023) n = 1023;
        }
    } else if (n < -1022) {
        x *= 0x1p-969;
        n += 969;
        if (n < -1022) {
            x *= 0x1p-969;
            n += 969;
            if (n < -1022) n = -1022;
        }
    }
    double result = x * (Number){.bits = (uint64_t)(1023 + n) << 52}.value;
    if (!result || __builtin_isinf(result)) *_errno() = 34;
    return result;
}

double log2(double x) {
    if (x == 0) { *_errno() = 34; return -__builtin_inf(); }
    if (x < 0) { *_errno() = 33; return __builtin_nan(""); }
    if (!__builtin_isfinite(x)) return x;
    int e;
    double m = frexp(x, &e);
    if (m < 0x1.6a09e667f3bcdp-1) { m *= 2; --e; }
    // log(m) = 2 atanh((m-1)/(m+1)), with |z| <= 0.172.
    double z = (m - 1) / (m + 1), sum = 0;
    for (int k = 23; k >= 1; k -= 2) sum = 1.0 / k + z * z * sum;
    return e + 0x1.71547652b82fep+1 * z * sum;
}

long long strtoll(const char *, char **, int);
long long strtoimax(const char *s, char **end, int base) { return strtoll(s, end, base); }
int wcsncpy_s(uint16_t *, size_t, const uint16_t *, size_t);
int wcscpy_s(uint16_t *out, size_t cap, const uint16_t *text) {
    return wcsncpy_s(out, cap, text, SIZE_MAX - 1);
}
