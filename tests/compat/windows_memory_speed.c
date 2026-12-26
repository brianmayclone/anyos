// SPDX-License-Identifier: MIT
// Prints the time of the memory functions of the C runtime in nanoseconds per
// call, the median of nine rounds. Exit code 0 if the results are right.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
#define CRT(type) __declspec(dllimport) type __cdecl
API(int) QueryPerformanceCounter(int64_t *);
API(int) QueryPerformanceFrequency(int64_t *);
API(uintptr_t) GetStdHandle(uint32_t);
API(int) WriteFile(uintptr_t, const void *, uint32_t, uint32_t *, void *);
API(void) ExitProcess(uint32_t);
API(void) RtlFillMemory(void *, size_t, int);
CRT(void *) memcpy(void *, const void *, size_t);
CRT(void *) memmove(void *, const void *, size_t);
CRT(void *) memset(void *, int, size_t);
CRT(int) memcmp(const void *, const void *, size_t);
CRT(void *) memchr(const void *, int, size_t);
CRT(size_t) strlen(const char *);
const int _fltused = 1;
enum { ROUNDS = 9, MOST = 1 << 20 };
static unsigned char x[MOST + 64], y[MOST + 64];
static int64_t frequency;
static size_t size;
static int wrong;
static void copy(void) { memcpy(y + 3, x, size); }
static void overlap(void) { memmove(x + 5, x, size); }
static void set(void) { memset(y, 7, size); }
static void fill(void) { RtlFillMemory(y, size, 7); }
static void compare(void) { wrong |= memcmp(x, y, size); }
static void look(void) { wrong |= memchr(x, 9, size) != NULL; }
static void length(void) { wrong |= strlen((char *)x) != size; }

static void line(const char *what, size_t bytes, uint32_t t) {
    char s[96], d[10];
    uint32_t n = 0, k = 0;
    while (what[n]) s[n] = what[n], ++n;
    for (uint32_t v = (uint32_t)bytes; v || !k; v /= 10) d[k++] = (char)('0' + v % 10);
    while (k) s[n++] = d[--k];
    while (n < 40) s[n++] = ' ';
    for (t /= 1; t || !k; t /= 10) d[k++] = (char)('0' + t % 10);
    if (k < 2) d[k++] = '0';
    while (k) { s[n++] = d[--k]; if (k == 1) s[n++] = '.'; }
    static const char end[] = " / 0\r\n";
    for (int i = 0; end[i]; ++i) s[n++] = end[i];
    WriteFile(GetStdHandle((uint32_t)-11), s, n, &n, NULL);
}
static void measure(const char *what, size_t bytes, void (*work)(void)) {
    uint32_t took[ROUNDS], calls = bytes > 100000 ? 40 : bytes > 1000 ? 2000 : 40000;
    size = bytes;
    for (uint32_t r = 0; r < ROUNDS; ++r) {
        int64_t from, to;
        QueryPerformanceCounter(&from);
        for (uint32_t i = 0; i < calls; ++i) work();
        QueryPerformanceCounter(&to);
        uint32_t t = (uint32_t)((double)(to - from) * 1e10 / (double)frequency / calls), k = r;
        while (k && took[k - 1] > t) took[k] = took[k - 1], --k;
        took[k] = t;
    }
    line(what, bytes, took[ROUNDS / 2]);
}
void start(void) {
    static const size_t sizes[] = {12, 40, 200, 4096, MOST};
    QueryPerformanceFrequency(&frequency);
    memset(x, 1, sizeof x);
    for (int i = 0; i < 5; ++i) {
        size_t n = sizes[i];
        memset(y, 1, sizeof y);
        measure("compare ", n, compare);
        measure("memchr ", n, look);
        measure("copy ", n, copy);
        measure("overlapping move ", n, overlap);
        measure("set ", n, set);
        measure("RtlFillMemory ", n, fill);
        x[n] = 0;
        measure("strlen ", n, length);
        x[n] = 1;
    }
    ExitProcess(wrong != 0);
}
