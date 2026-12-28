// SPDX-License-Identifier: MIT
// KUSER_SHARED_DATA, the page at 0x7ffe0000 from which Go and other runtimes
// take the time. Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint64_t U64;
typedef uintptr_t Handle;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(U) SetErrorMode(U);
API(size_t) VirtualQuery(const void *, void *, size_t);
API(void *) VirtualAlloc(void *, size_t, U, U);
API(int) VirtualProtect(void *, size_t, U, U *);
API(int) VirtualFree(void *, size_t, U);
API(int) ReadProcessMemory(Handle, const void *, void *, size_t, size_t *);
API(int) WriteProcessMemory(Handle, void *, const void *, size_t, size_t *);
API(U64) GetTickCount64(void);
API(void) GetSystemTimePreciseAsFileTime(U64 *);
API(void) Sleep(U);
API(int) IsProcessorFeaturePresent(U);
API(wchar_t *) GetCommandLineW(void);
API(U) GetModuleFileNameW(Handle, wchar_t *, U);
API(int) CreateProcessW(const wchar_t *, wchar_t *, void *, void *, int, U, void *, const wchar_t *, void *, void *);
API(U) WaitForSingleObject(Handle, U);
API(int) GetExitCodeProcess(Handle, U *);
API(int) TerminateProcess(Handle, U);
API(Handle) CreateThread(void *, size_t, void *, void *, U, U *);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)
#define PAGE ((volatile uint8_t *)0x7ffe0000)
enum { INTERRUPT = 8, SYSTEM = 0x14, MAJOR = 0x26c, FEATURES = 0x274, TICKS = 0x320 };
typedef struct { Handle process, thread; U pid, tid; } Child;

static U64 clock_at(U at) {
    volatile U *t = (volatile U *)(PAGE + at);
    for (;;) {
        U high = t[1], low = t[0];
        if (high == t[2]) return (U64)high << 32 | low;
    }
}
static void region(U offset, U size, U state, U protect) {
    struct { uintptr_t base, allocation; U initial; 
#ifndef _M_IX86
             U partition;
#endif
             size_t size; U state, protect, type; } r;
    CHECK(VirtualQuery((void *)(PAGE + offset), &r, sizeof r));
    CHECK(r.base == (uintptr_t)PAGE + offset && r.allocation == (uintptr_t)PAGE && r.size == size);
    CHECK(r.state == state && r.protect == protect && r.initial == 2 && r.type == 0x20000);
}
static Child begin(const wchar_t *argument, U flags) {
    static wchar_t path[300], line[340];
    static uint8_t startup[104];
    Child c = {0};
    U n = GetModuleFileNameW(0, path, 300), k = 0;
    startup[0] = sizeof(void *) == 4 ? 68 : 104;
    line[k++] = '"';
    for (U i = 0; i < n; ++i) line[k++] = path[i];
    line[k++] = '"';
    line[k++] = ' ';
    line[k++] = *argument;
    line[k] = 0;
    CHECK(CreateProcessW(path, line, NULL, NULL, 0, flags, NULL, NULL, startup, &c));
    return c;
}
static U ends(const wchar_t *how) {
    Child c = begin(how, 0);
    U code = 0;
    CHECK(!WaitForSingleObject(c.process, 10000));
    CHECK(GetExitCodeProcess(c.process, &code));
    return code;
}
// Multiplies, as 64-bit division needs a runtime library in 32 bit
static U64 filetime(U64 ms) { return ms * 10000; }
// Never goes back and never shows half an update, also while others write it
static volatile U failed;
static U __stdcall watch(void *at) {
    U offset = (U)(uintptr_t)at;
    U64 last = clock_at(offset), end = GetTickCount64() + 2000;
    while (GetTickCount64() < end)
        for (U i = 0; i < 10000; ++i) {
            U64 now = clock_at(offset);
            if (now < last || now - last > 5000000) failed = __LINE__;
            last = now;
        }
    return 0;
}

void mainCRTStartup(void) {
    const wchar_t *line = GetCommandLineW();
    while (line[1]) ++line;
    if (*line == 'w') {
        *(volatile U *)(PAGE + MAJOR) = 10;
        ExitProcess(1);
    }
    if (*line == 'f') {
        __asm__ volatile("int $0x29" : : "c"(7));
        ExitProcess(1);
    }

    SetErrorMode(0x8003); // no window about the children that crash
    region(0, 0x1000, 0x1000, 2);
    region(0x1000, 0xf000, 0x2000, 0);
    region(0xf000, 0x1000, 0x2000, 0);
    U old;
    size_t done = 0;
    uint8_t value = 1;
    CHECK(!VirtualProtect((void *)PAGE, 4096, 4, &old) && GetLastError() == 5);
    CHECK(!VirtualFree((void *)PAGE, 0, 0x8000));
    CHECK(!VirtualAlloc((void *)PAGE, 4096, 0x3000, 4));
    CHECK(!WriteProcessMemory((Handle)-1, (void *)(PAGE + FEATURES), &value, 1, &done) && !done);
    region(0, 0x1000, 0x1000, 2);
    CHECK(ends(L"w") == 0xc0000005);
    CHECK(ends(L"f") == 0xc0000409); // PF_FASTFAIL_AVAILABLE

    CHECK(*(volatile U *)(PAGE + MAJOR) == 10 && *(volatile U *)(PAGE + 0x30) == ('C' | ':' << 16));
    CHECK(*(volatile uint16_t *)(PAGE + 0x26a) == 9);
    for (U i = 0; i < 70; ++i)
        if (!!IsProcessorFeaturePresent(i) != (i < 64 && PAGE[FEATURES + i])) ExitProcess(1000 + i);
    CHECK(IsProcessorFeaturePresent(10) && IsProcessorFeaturePresent(23) && !IsProcessorFeaturePresent(7));

    static uint8_t copy[4096];
    Child c = begin(L"x", 4);
    // PE32 programs cannot read the memory of other processes yet.
    if (sizeof(void *) == 4) for (U i = 0; i < 4096; ++i) ((volatile uint8_t *)copy)[i] = PAGE[i];
    else CHECK(ReadProcessMemory(c.process, (void *)PAGE, copy, 4096, &done) && done == 4096);
    CHECK(!WriteProcessMemory(c.process, (void *)(PAGE + FEATURES), &value, 1, &done));
    TerminateProcess(c.process, 0);
    for (U i = 0; i < 64; ++i) CHECK(copy[FEATURES + i] == PAGE[FEATURES + i]);

    // Right after a pause, too, when all processors may have been idle
    U late = 0;
    for (U i = 0; i < 40; ++i) {
        U64 before, after, wall, run;
        Sleep(i < 38 ? 30 : 1000);
        run = clock_at(INTERRUPT);
        U64 now = GetTickCount64();
        GetSystemTimePreciseAsFileTime(&before);
        wall = clock_at(SYSTEM);
        GetSystemTimePreciseAsFileTime(&after);
        CHECK(run < filetime(now + 1) && wall <= after);
        late += filetime(now) > run + 30000 || before > wall + 30000;
        U64 ticks = (U64)*(volatile U *)(PAGE + TICKS) * *(volatile U *)(PAGE + 4) >> 24;
        CHECK(ticks <= now && now - ticks < 60);
    }
    CHECK(late < 4);

    Handle threads[4];
    for (U i = 0; i < 4; ++i)
        CHECK(threads[i] = CreateThread(NULL, 0, watch, (void *)(uintptr_t)(i & 1 ? SYSTEM : INTERRUPT), 0, NULL));
    for (U i = 0; i < 4; ++i) CHECK(!WaitForSingleObject(threads[i], 20000));
    if (failed) ExitProcess(failed);
    ExitProcess(0);
}
