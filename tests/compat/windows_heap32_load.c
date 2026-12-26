// SPDX-License-Identifier: MIT
// The PE32 process heap under load, with the figures on the console:
//  no argument  speed of small blocks with one and eight threads, and the
//               address space before, during and after 400,000 blocks
//  x            runs code in a block of the process heap: ends with 42 if that
//               is allowed, with 0xc0000005 if data is not executed
//  e            the program ends while eight threads use the heap: 7
//  d            HeapDestroy releases the blocks of its heap and no others: 0
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetProcessHeap(void);
API U HeapCreate(U, U, U);
API int HeapDestroy(U);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API int HeapValidate(U, U, const void *);
API int HeapWalk(U, void *);
API U CreateThread(void *, U, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(U, U);
API void Sleep(U);
API int QueryPerformanceCounter(int64_t *);
API int QueryPerformanceFrequency(int64_t *);
API U VirtualQuery(const void *, U *, U);
API const char *GetCommandLineA(void);
API int GetExitCodeThread(U, U *);
API U GetStdHandle(U);
API int WriteFile(U, const void *, U, U *, void *);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

int _fltused; // the linker asks for it where floats are used
static char line[200];
static void figure(const char *name, U value) {
    U n = 0;
    char digits[12];
    while (*name) line[n++] = *name++;
    U k = 0;
    do digits[k++] = '0' + value % 10; while (value /= 10);
    while (k) line[n++] = digits[--k];
    line[n++] = '\n';
    WriteFile(GetStdHandle(-11u), line, n, &k, 0);
}
static U taken_kib(void) {
    U m[7], total = 0;
    for (U at = 0x10000; at < 0x7fff0000 && VirtualQuery((void *)at, m, sizeof m) && m[3]; at = m[0] + m[3])
        if (m[4] != 0x10000) total += m[3] / 1024;
    return total;
}
static float seconds(int64_t from) {
    int64_t now, rate;
    QueryPerformanceCounter(&now), QueryPerformanceFrequency(&rate);
    return (float)(int32_t)(now - from) / (float)(int32_t)rate;
}
static volatile U forever;
static U __stdcall pairs(void *count) {
    U heap = GetProcessHeap(), seed = (U)&heap;
    void *keep[64] = {0};
    for (U i = 0; i < (U)count || forever; i++) {
        seed = seed * 1664525 + 1013904223;
        U k = seed >> 26;
        if (keep[k] && !HeapFree(heap, 0, keep[k])) return 1;
        if (!(keep[k] = HeapAlloc(heap, 0, (seed >> 8) % 500 + 1))) return 2;
    }
    for (U k = 0; k < 64; k++) if (keep[k]) HeapFree(heap, 0, keep[k]);
    return 0;
}
static void run(const char *name, U threads, U count) {
    U t[8];
    int64_t from;
    QueryPerformanceCounter(&from);
    for (U i = 0; i < threads; i++) CHECK(2, t[i] = CreateThread(0, 0, pairs, (void *)count, 0, 0));
    for (U i = 0; i < threads; i++) {
        U code = 1;
        CHECK(3, !WaitForSingleObject(t[i], 300000) && GetExitCodeThread(t[i], &code) && !code);
    }
    figure(name, (U)(seconds(from) * 1e9f / (float)(int32_t)count));
}
static void *blocks[400000];
static void destroy(void) {
    U heap = GetProcessHeap(), a = HeapCreate(0, 0, 0), b = HeapCreate(0, 0, 0), local = 0;
    U *other = HeapAlloc(b, 0, 64), *own = HeapAlloc(heap, 0, 64);
    CHECK(10, a && b && other && own);
    *other = 11, *own = 12;
    U first = 0;
    for (U round = 0; round < 40; round++) {
        U h = round ? HeapCreate(0, 0, 0) : a;
        CHECK(11, h);
        for (U i = 0; i < 20000; i++) CHECK(12, blocks[i] = HeapAlloc(h, 0, i % 700 + 1));
        CHECK(13, HeapValidate(h, 0, blocks[5]) && !HeapValidate(b, 0, blocks[5]) && !HeapValidate(heap, 0, blocks[5]));
        CHECK(14, !HeapValidate(h, 0, (char *)blocks[5] + 8) && !HeapValidate(h, 0, &local) && !HeapValidate(h, 0, (void *)16));
        CHECK(15, HeapDestroy(h) && !HeapDestroy(h));
        if (round == 2) first = taken_kib();
    }
    CHECK(16, taken_kib() <= first + 1024);
    CHECK(17, *other == 11 && *own == 12 && HeapValidate(b, 0, other) && HeapValidate(heap, 0, own));
    // A walk from a pointer that is no block ends.
    U entry[7] = {(U)own + 8};
    CHECK(18, !HeapWalk(heap, entry));
    entry[0] = (U)&local;
    CHECK(19, !HeapWalk(heap, entry));
    CHECK(20, HeapFree(b, 0, other) && HeapFree(heap, 0, own) && !HeapFree(heap, 0, own));
    ExitProcess(0);
}
void mainCRTStartup(void) {
    const char *args = GetCommandLineA();
    while (args[1]) ++args;
    U heap = GetProcessHeap(), id;
    if (args[-1] == ' ' && *args == 'x') {
        uint8_t *code = HeapAlloc(heap, 0, 16);
        static const uint8_t ret42[] = {0xb8, 42, 0, 0, 0, 0xc3};
        for (U i = 0; i < sizeof ret42; i++) code[i] = ret42[i];
        ExitProcess(((U(__cdecl *)(void))code)());
    }
    if (args[-1] == ' ' && *args == 'd') destroy();
    if (args[-1] == ' ' && *args == 'e') {
        forever = 1;
        for (U i = 0; i < 8; i++) CreateThread(0, 0, pairs, 0, 0, &id);
        Sleep(200);
        ExitProcess(7);
    }
    for (U i = 0; i < 3; i++) {
        run("ns per block, 1 thread: ", 1, 300000);
        run("ns per block and thread, 8 threads: ", 8, 100000);
    }
    figure("KiB of address space before: ", taken_kib());
    for (U i = 0; i < 400000; i++) CHECK(4, blocks[i] = HeapAlloc(heap, 0, i % 900 + 1));
    figure("KiB with 400000 blocks: ", taken_kib());
    for (U i = 0; i < 400000; i++) CHECK(5, HeapFree(heap, 0, blocks[i]));
    figure("KiB after: ", taken_kib());
    ExitProcess(0);
}
