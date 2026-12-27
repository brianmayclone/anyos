// SPDX-License-Identifier: MIT
// Small blocks of VirtualAlloc: fresh ones are empty, single pages keep their
// own protection and can be given back, and threads can use one together.
// Any argument measures how long taking, filling and returning 64 KiB takes.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API void *VirtualAlloc(void *, size_t, U, U);
API int VirtualFree(void *, size_t, U);
API int VirtualProtect(void *, size_t, U, U *);
API int ReadProcessMemory(uintptr_t, const void *, void *, size_t, size_t *);
API int WriteProcessMemory(uintptr_t, void *, const void *, size_t, size_t *);
API U GetWriteWatch(U, void *, size_t, void **, uintptr_t *, U *);
API uintptr_t CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(uintptr_t, U);
API int CloseHandle(uintptr_t);
API int QueryPerformanceCounter(int64_t *);
API int QueryPerformanceFrequency(int64_t *);
API const char *GetCommandLineA(void);
API uintptr_t GetStdHandle(U);
API int WriteFile(uintptr_t, const void *, U, U *, void *);
int _fltused = 0x9875;
#define SELF ((uintptr_t)-1)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { PAGE = 4096, SIZE = 65536, COMMIT = 0x1000, RESERVE = 0x2000, DECOMMIT = 0x4000, RELEASE = 0x8000 };

static int empty(const volatile uint8_t *p, U bytes) {
    for (U i = 0; i < bytes; i += 512) if (*(const volatile uint64_t *)(p + i)) return 0;
    return 1;
}
static void fill(volatile uint8_t *p, U bytes, uint64_t with) {
    for (U i = 0; i < bytes; i += 512) *(volatile uint64_t *)(p + i) = with;
}

static volatile uint8_t *common;
static volatile int32_t go;
static U __stdcall worker(void *arg) {
    U me = (U)(uintptr_t)arg;
    for (int round = 1; round <= 300; ++round) {
        while (go < round * 8) {}
        for (U i = me; i < 16; i += 4) common[i * PAGE + me] += 1;
        __atomic_fetch_add(&go, 1, __ATOMIC_ACQ_REL);
    }
    return 0;
}

static void together(void) {
    uintptr_t threads[4];
    for (U i = 0; i < 4; ++i) CHECK(threads[i] = CreateThread(0, 0, worker, (void *)(uintptr_t)i, 0, 0));
    for (int round = 1; round <= 300; ++round) {
        CHECK(common = VirtualAlloc(0, SIZE, COMMIT | RESERVE, 4));
        __atomic_store_n(&go, round * 8, __ATOMIC_RELEASE);
        while (go != round * 8 + 4) {}
        for (U i = 0; i < 16; ++i) for (U j = 0; j < 8; ++j) CHECK(common[i * PAGE + j] == (j == i % 4));
        CHECK(VirtualFree((void *)common, 0, RELEASE));
    }
    for (U i = 0; i < 4; ++i) CHECK(!WaitForSingleObject(threads[i], 60000) && CloseHandle(threads[i]));
}

static void measure(void) {
    int64_t from, to, second;
    QueryPerformanceFrequency(&second);
    QueryPerformanceCounter(&from);
    for (int i = 0; i < 20000; ++i) {
        uint8_t *p = VirtualAlloc(0, SIZE, COMMIT | RESERVE, 4);
        CHECK(p);
        fill(p, SIZE, 1);
        CHECK(VirtualFree(p, 0, RELEASE));
    }
    QueryPerformanceCounter(&to);
    U ns = (U)((double)(to - from) * 1e9 / (double)second / 20000);
    char text[] = "SMALL 64 KiB 00000000 ns\n";
    for (int i = 20; i > 12; --i, ns /= 10) text[i] = (char)('0' + ns % 10);
    WriteFile(GetStdHandle((U)-11), text, sizeof text - 1, &ns, 0);
}

void mainCRTStartup(void) {
    U old;
    size_t done;
    // Memory that another block has used before is empty again.
    for (int i = 0; i < 500; ++i) {
        U bytes = (U)(i % 16 + 1) * PAGE;
        uint8_t *p = VirtualAlloc(0, bytes, COMMIT | RESERVE, 4);
        CHECK(p && !*(volatile uint64_t *)(p + (U)(i % 7 * PAGE) % bytes) && empty(p, bytes));
        fill(p, bytes, 0x5a5a5a5a5a5a5a5aull);
        CHECK(VirtualFree(p, 0, RELEASE));
    }
    // One page is only for reading, one is not there.
    uint8_t *p = VirtualAlloc(0, SIZE, COMMIT | RESERVE, 4);
    uint64_t word = 7, back = 0;
    CHECK(p && VirtualProtect(p + 3 * PAGE, PAGE, 2, &old) && old == 4);
    CHECK(VirtualFree(p + 5 * PAGE, PAGE, DECOMMIT));
    p[0] = 1;
    CHECK(empty(p + 3 * PAGE, PAGE) && !WriteProcessMemory(SELF, p + 5 * PAGE, &word, 8, &done));
    CHECK(!ReadProcessMemory(SELF, p + 5 * PAGE, &back, 8, &done));
    p[6 * PAGE] = 1;
    // A page that is given back and taken again is empty, its neighbours stay.
    p[4 * PAGE] = 9;
    CHECK(VirtualFree(p + 6 * PAGE, PAGE, DECOMMIT) && VirtualAlloc(p + 6 * PAGE, PAGE, COMMIT, 4) == p + 6 * PAGE);
    CHECK(VirtualAlloc(p + 5 * PAGE, PAGE, COMMIT, 4) == p + 5 * PAGE);
    CHECK(empty(p + 5 * PAGE, 2 * PAGE) && p[4 * PAGE] == 9 && p[0] == 1);
    CHECK(VirtualFree(p, 0, RELEASE) && !ReadProcessMemory(SELF, p, &back, 8, &done));
    // Only what is committed exists.
    CHECK(p = VirtualAlloc(0, SIZE, RESERVE, 4));
    CHECK(VirtualAlloc(p, 2 * PAGE, COMMIT, 4) == p);
    p[0] = 1;
    CHECK(empty(p + PAGE, PAGE) && !ReadProcessMemory(SELF, p + 2 * PAGE, &back, 8, &done));
    CHECK(VirtualFree(p, 0, RELEASE));
    // WXE has neither guard pages nor watched memory and says so. Once it has
    // them, a neighbour must not open the guard or count as written.
    CHECK(p = VirtualAlloc(0, SIZE, COMMIT | RESERVE, 4));
    if (VirtualProtect(p + 2 * PAGE, PAGE, 0x104, &old)) {
        p[PAGE] = 1;
        CHECK(!ReadProcessMemory(SELF, p + 2 * PAGE, &back, 8, &done));
    }
    CHECK(VirtualFree(p, 0, RELEASE));
    if ((p = VirtualAlloc(0, SIZE, COMMIT | RESERVE | 0x200000, 4))) {
        void *written[16];
        uintptr_t count = 16;
        p[3 * PAGE] = 1;
        CHECK(!GetWriteWatch(0, p, SIZE, written, &count, &old) && count == 1 && written[0] == p + 3 * PAGE);
        CHECK(VirtualFree(p, 0, RELEASE));
    }
    together();
    const char *line = GetCommandLineA();
    U quoted = 0;
    while (*line && (quoted || *line != ' ')) quoted ^= *line++ == '"';
    while (*line == ' ') ++line;
    if (*line) measure();
    ExitProcess(0);
}
