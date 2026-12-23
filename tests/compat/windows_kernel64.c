// SPDX-License-Identifier: MIT
// PE32+: thread pool timers and waits, views at an address, path and CRT
// functions that Office and its script engine import.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(void) Sleep(U);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(int) CloseHandle(H);
API(U) WaitForSingleObject(H, U);
API(uint64_t) GetTickCount64(void);
API(void *) CreateThreadpoolTimer(void (*)(void *, void *, void *), void *, void *);
API(void) SetThreadpoolTimer(void *, const int64_t *, U, U);
API(void) WaitForThreadpoolTimerCallbacks(void *, int);
API(void) CloseThreadpoolTimer(void *);
API(int) IsThreadpoolTimerSet(void *);
API(void *) CreateThreadpoolWait(void (*)(void *, void *, void *, U), void *, void *);
API(void) SetThreadpoolWait(void *, H, const int64_t *);
API(void) WaitForThreadpoolWaitCallbacks(void *, int);
API(void) CloseThreadpoolWait(void *);
API(int) TrySubmitThreadpoolCallback(void (*)(void *, void *), void *, void *);
API(void) SetEventWhenCallbackReturns(void *, H);
API(H) CreateFileMappingW(H, void *, U, U, U, const W *);
API(void *) MapViewOfFileEx(H, U, U, U, H, void *);
API(void *) MapViewOfFileFromApp(H, U, uint64_t, H);
API(int) UnmapViewOfFile(const void *);
API(void *) VirtualAlloc(void *, H, U, U);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(U) GetFileSize(H, U *);
API(int) ReadFile(H, void *, U, U *, void *);
API(U) SetFilePointer(H, int, int *, U);
API(int) DeleteFileW(const W *);
API(long) PathCchRemoveFileSpec(W *, H);
API(long) PathCchRemoveBackslash(W *, H);
API(int) SetEnvironmentVariableA(const char *, const char *);
API(U) GetEnvironmentVariableW(const W *, W *, U);
API(unsigned char) RtlAddFunctionTable(void *, U, uint64_t);
API(unsigned char) RtlDeleteFunctionTable(void *);
API(void *) RtlLookupFunctionEntry(uint64_t, uint64_t *, void *);
API(double) nextafter(double, double);
API(float) nextafterf(float, float);
API(double) nearbyint(double);
API(double) scalbn(double, int);
API(long) lrint(double);
API(short) _ldclass(double);
int _fltused;

static H done;
static volatile long ticks, results[2], simple;
static void tick(void *instance, void *context, void *timer) {
    if (instance && timer && context == &ticks && __atomic_add_fetch(&ticks, 1, __ATOMIC_SEQ_CST) == 3)
        SetEvent(done);
}
static void waited(void *instance, void *context, void *wait, U result) {
    if (instance && wait && context == results) {
        __atomic_add_fetch(&results[result == 258], 1, __ATOMIC_SEQ_CST);
        SetEvent(done);
    }
}
static void once(void *instance, void *context) {
    simple = context == &simple;
    SetEventWhenCallbackReturns(instance, done);
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static void pool(void) {
    done = CreateEventW(NULL, 0, 0, NULL);
    void *timer = CreateThreadpoolTimer(tick, (void *)&ticks, NULL);
    CHECK(1, done && timer && !IsThreadpoolTimerSet(timer));
    int64_t due = -300000; // 30 ms
    uint64_t begin = GetTickCount64();
    SetThreadpoolTimer(timer, &due, 20, 0);
    CHECK(2, IsThreadpoolTimerSet(timer) && !WaitForSingleObject(done, 5000));
    CHECK(3, GetTickCount64() - begin >= 65);
    SetThreadpoolTimer(timer, NULL, 0, 0);
    WaitForThreadpoolTimerCallbacks(timer, 1);
    long seen = ticks;
    Sleep(80);
    CHECK(4, ticks == seen && !IsThreadpoolTimerSet(timer));
    CloseThreadpoolTimer(timer);

    H event = CreateEventW(NULL, 0, 0, NULL);
    void *wait = CreateThreadpoolWait(waited, (void *)results, NULL);
    CHECK(5, event && wait);
    SetThreadpoolWait(wait, event, NULL);
    Sleep(30);
    CHECK(6, !results[0] && !results[1]);
    SetEvent(event);
    CHECK(7, !WaitForSingleObject(done, 5000) && results[0] == 1 && !results[1]);
    // One registration serves one callback. A second one can time out.
    SetEvent(event);
    CHECK(8, WaitForSingleObject(done, 60) == 258 && !WaitForSingleObject(event, 0));
    SetThreadpoolWait(wait, event, &due);
    CHECK(9, !WaitForSingleObject(done, 5000) && results[0] == 1 && results[1] == 1);
    SetThreadpoolWait(wait, 0, NULL);
    WaitForThreadpoolWaitCallbacks(wait, 1);
    CloseThreadpoolWait(wait);
    CloseHandle(event);
    CHECK(10, TrySubmitThreadpoolCallback(once, (void *)&simple, NULL) && !WaitForSingleObject(done, 5000) && simple);
}

static void views(void) {
    H section = CreateFileMappingW((H)-1, NULL, 4, 0, 0x20000, NULL);
    volatile U *a = MapViewOfFileEx(section, 2, 0, 0, 0, NULL);
    CHECK(20, section && a);
    a[0x4000] = 77; // second allocation unit
    volatile U *b = MapViewOfFileFromApp(section, 4, 0x10000, 0x1000);
    CHECK(21, b && *b == 77);
    CHECK(22, !MapViewOfFileEx(section, 4, 0, 0, 0, (void *)a) && GetLastError() == 487);
    CHECK(23, !MapViewOfFileEx(section, 4, 0, 0, 0, (char *)a + 4096) && GetLastError() == 1132);
    CHECK(24, UnmapViewOfFile((void *)a));
    CHECK(25, MapViewOfFileEx(section, 4, 0, 0, 0, (void *)a) == a && a[0x4000] == 77);
    CHECK(26, UnmapViewOfFile((void *)a) && UnmapViewOfFile((void *)b) && CloseHandle(section));
}

// A writable section larger than its file extends the file with zeros.
static void growth(void) {
    static const W name[] = L"C:\\Windows\\Temp\\wxe-grow.bin";
    H file = CreateFileW(name, 0xc0000000, 0, NULL, 2, 0x80, 0);
    CHECK(60, file != (H)-1 && !CreateFileMappingW(file, NULL, 4, 0, 0, NULL) && GetLastError() == 1006);
    CHECK(61, !CreateFileMappingW(file, NULL, 2, 0, 0x3000, NULL) && GetLastError() == 8 && !GetFileSize(file, NULL));
    H section = CreateFileMappingW(file, NULL, 4, 0, 0x3004, NULL);
    CHECK(62, section && GetFileSize(file, NULL) == 0x3004);
    U *view = MapViewOfFileEx(section, 2, 0, 0, 0, NULL), value = 1, got = 0;
    CHECK(63, view && !view[0] && !view[0xc00]);
    view[0xc00] = 0x12345678;
    CHECK(64, UnmapViewOfFile(view) && CloseHandle(section));
    CHECK(65, SetFilePointer(file, 0x3000, NULL, 0) == 0x3000 && ReadFile(file, &value, 4, &got, NULL) && got == 4 &&
              value == 0x12345678);
    CHECK(66, CloseHandle(file) && DeleteFileW(name));
}

static void paths(void) {
    W a[] = L"C:\\dir\\file.txt", b[] = L"C:\\file", c[] = L"C:\\dir\\", root[] = L"C:\\", value[8];
    CHECK(30, !PathCchRemoveFileSpec(a, 16) && same(a, L"C:\\dir"));
    CHECK(31, !PathCchRemoveFileSpec(b, 8) && same(b, L"C:\\") && PathCchRemoveFileSpec(b, 8) == 1);
    CHECK(32, !PathCchRemoveBackslash(c, 8) && same(c, L"C:\\dir") && PathCchRemoveBackslash(c, 8) == 1);
    CHECK(33, PathCchRemoveBackslash(root, 4) == 1 && same(root, L"C:\\") && PathCchRemoveFileSpec(NULL, 4) < 0);
    CHECK(34, SetEnvironmentVariableA("WXE_K64", "ja") && GetEnvironmentVariableW(L"WXE_K64", value, 8) == 2 &&
              same(value, L"ja") && SetEnvironmentVariableA("WXE_K64", NULL) &&
              !GetEnvironmentVariableW(L"WXE_K64", value, 8));
}

static void numbers(void) {
    volatile double one = 1, zero = 0, half = 2.5, neg = -0.25;
    CHECK(40, nextafter(one, 2) == 1 + 0x1p-52 && nextafter(one, 0) == 1 - 0x1p-53 && nextafter(zero, -1) == -0x1p-1074);
    CHECK(41, nextafter(-one, 0) == -1 + 0x1p-53 && nextafter(one, 1) == 1);
    CHECK(42, nextafterf(1, 2) == 1 + 0x1p-23f && nextafterf(0, 1) == 0x1p-149f);
    CHECK(43, nearbyint(half) == 2 && nearbyint(3.5) == 4 && nearbyint(-half) == -2 && 1 / nearbyint(neg) < 0);
    CHECK(44, nearbyint(0x1p60) == 0x1p60 && lrint(half) == 2 && lrint(-1.75) == -2 && lrint(1e12) == (long)0x80000000);
    CHECK(45, scalbn(one, 10) == 1024 && _ldclass(zero) == 0 && _ldclass(one) == -1 && _ldclass(1 / zero) == 1);
}

static void functions(void) {
    static struct { U begin, end, unwind; } table[2] = {{0x100, 0x140, 0x300}, {0x140, 0x180, 0x304}};
    // Loaded modules take precedence, so the code range must lie outside of them.
    uint8_t *code = VirtualAlloc(NULL, 0x1000, 0x3000, 4);
    uint64_t base = 0;
    CHECK(50, code && RtlAddFunctionTable(table, 2, (uint64_t)code));
    CHECK(51, RtlLookupFunctionEntry((uint64_t)code + 0x150, &base, NULL) == &table[1] && base == (uint64_t)code);
    CHECK(52, RtlDeleteFunctionTable(table) && !RtlDeleteFunctionTable(table));
    CHECK(53, RtlLookupFunctionEntry((uint64_t)code + 0x150, &base, NULL) != &table[1]);
}

void mainCRTStartup(void) {
    numbers();
    paths();
    views();
    growth();
    functions();
    pool();
    ExitProcess(0);
}
