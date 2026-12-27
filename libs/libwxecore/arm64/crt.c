// SPDX-License-Identifier: MIT
// Scalar replacements for x86 NASM/SSE leaves. The same allocation services
// back both CRTs, so a pointer may cross their DLL boundary.
#include <stdint.h>
#include <stddef.h>

__declspec(dllimport) void *WxeRawAlloc(size_t);
__declspec(dllimport) void *WxeRawRealloc(void *, size_t);
__declspec(dllimport) size_t WxeRawSize(void *);
__declspec(dllimport) int WxeRawFree(void *);
__declspec(dllimport) int NtTerminateProcess(void *, unsigned);

int *_errno(void) {
    unsigned char *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return (int *)(teb + 0x1ff0);
}

int WxeDecimalPoint(const void *locale) { (void)locale; return '.'; }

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
void _exit(int status) { NtTerminateProcess((void *)-1, status); __builtin_trap(); }
