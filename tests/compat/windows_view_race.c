// SPDX-License-Identifier: MIT
// Threads read views of a file and protect parts of them while another process
// writes the file. After each burst the views show what is in the file.
// With "=" as argument the threads use other memory, to compare the speed.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API U CALL SetFilePointer(H, int, int *, U);
API int CALL CloseHandle(H);
API int CALL DeleteFileW(const W *);
API H CALL CreateFileMappingW(H, void *, U, U, U, const W *);
API void *CALL MapViewOfFile(H, U, U, U, size_t);
API int CALL UnmapViewOfFile(const void *);
API int CALL VirtualProtect(void *, size_t, U, U *);
API const W *CALL GetCommandLineW(void);
API U CALL GetModuleFileNameW(H, W *, U);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API H CALL CreateThread(void *, size_t, U(CALL *)(void *), void *, U, U *);
API H CALL CreateEventW(void *, int, int, const W *);
API int CALL SetEvent(H);
API U CALL WaitForSingleObject(H, U);
API int CALL TerminateProcess(H, U);
API int CALL GetExitCodeProcess(H, U *);
API U CALL GetTickCount(void);
API H CALL GetStdHandle(U);
API __declspec(noreturn) void CALL ExitProcess(U);
#define PAGE 4096
#define WORDS (PAGE / 4)
#define PAGES 160
#define CHECK(ok, code) do { if (!(ok)) ExitProcess(code); } while (0)
static const W *const F = L"C:\\race.bin";
static U buffer[PAGES * WORDS];
static const volatile U *shared;
static H section;
static volatile int stop;
static volatile U loops[2];
static H go, done;

static U other[PAGES * WORDS];
static int plain;

static void fill(H file, U value) {
    U n;
    // Page by page, so that readers find some old and some new ones.
    for (U i = 0; i < WORDS; ++i) buffer[i] = value;
    CHECK(!SetFilePointer(file, 0, 0, 0), 30);
    for (U i = 0; i < PAGES; ++i) CHECK(WriteFile(file, buffer, PAGE, &n, 0) && n == PAGE, 31);
}
static void say(const char *text, U n) {
    char line[60];
    U at = 0, done, digits = 1;
    while (*text) line[at++] = *text++;
    for (U rest = n; rest >= 10; rest /= 10) ++digits;
    for (U i = digits; i--; n /= 10) line[at + i] = (char)('0' + n % 10);
    line[at += digits] = '\n';
    WriteFile(GetStdHandle((U)-11), line, at + 1, &done, 0);
}
static void writer(void) {
    H file = CreateFileW(F, 0x40000000, 7, 0, 3, 0, 0);
    for (U value = 1;; value += 3) {
        CHECK(!WaitForSingleObject(go, 60000), 32);
        for (U i = 0; i < 3; ++i) fill(file, value + i);
        SetEvent(done);
    }
}
static U CALL reader(void *from) {
    U sum = 0;
    for (U i = (U)(uintptr_t)from; !stop; ++i) sum += (plain ? other : shared)[i % PAGES * WORDS], loops[0] += !(i % 1024);
    return sum;
}
// Every page must be there after its protection has changed.
static U CALL protector(void *unused) {
    (void)unused;
    U old;
    for (U round = 0; !stop; ++round) {
        volatile U *view = MapViewOfFile(section, 4, 0, 0, 0);
        U *part = (U *)view + round % (PAGES - 40) * WORDS;
        CHECK(view && VirtualProtect(part, 40 * PAGE, 1, &old) && VirtualProtect(part, 40 * PAGE, 2, &old) && old == 1, 40);
        for (U i = 0; i < 40; ++i) old = ((volatile U *)part)[i * WORDS];
        CHECK(UnmapViewOfFile((void *)view), 41);
        ++loops[1];
    }
    return 0;
}

void mainCRTStartup(void) {
    U n, begin = GetTickCount();
    static U startup[26];
    startup[0] = (U)(sizeof(void *) == 8 ? 104 : 68);
    go = CreateEventW(0, 0, 0, L"wxe-race-go"), done = CreateEventW(0, 0, 0, L"wxe-race-done");
    for (const W *s = GetCommandLineW(); *s; ++s) {
        if (*s == '#') writer();
        plain |= *s == '=';
    }
    H file = CreateFileW(F, 0xc0000000, 7, 0, 2, 0, 0);
    fill(file, 0);
    CloseHandle(file);
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    section = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    shared = MapViewOfFile(section, 4, 0, 0, 0);
    CHECK(shared, 10);
    W self[300], line[] = L"race #";
    H process[4], thread[4];
    CHECK(GetModuleFileNameW(0, self, 300) && CreateProcessW(self, line, 0, 0, 0, 0, 0, 0, startup, process), 11);
    for (U i = 0; i < 3; ++i) thread[i] = CreateThread(0, 0, reader, (void *)(uintptr_t)(i * 50), 0, 0);
    thread[3] = CreateThread(0, 0, plain ? reader : protector, 0, 0, 0);
    U total = 0;
    for (U value = 3; GetTickCount() - begin < 40000; value += 3) {
        total = value;
        SetEvent(go);
        while (WaitForSingleObject(done, 1000))
        {
            // The writer failed: its code and 100.
            if (!WaitForSingleObject(process[0], 0) && GetExitCodeProcess(process[0], &n)) ExitProcess(100 + n);
            if (GetTickCount() - begin > 60000) {
                say("too slow, times written: ", value - 3);
                say("1024 pages read: ", loops[0]);
                say("times protected: ", loops[1]);
                ExitProcess(12);
            }
        }
        CHECK(!SetFilePointer(file, 0, 0, 0) && ReadFile(file, buffer, sizeof buffer, &n, 0) && n == sizeof buffer, 13);
        for (U i = 0; i < PAGES; ++i) {
            CHECK(buffer[i * WORDS] == value, 14);
            CHECK(shared[i * WORDS] == value && shared[i * WORDS + WORDS - 1] == value, 15);
        }
    }
    stop = 1;
    say("times written: ", total);
    say("times protected: ", loops[1]);
    CHECK(CloseHandle(file), 18);
    say("milliseconds: ", GetTickCount() - begin);
    for (U i = 0; i < 4; ++i) CHECK(!WaitForSingleObject(thread[i], 20000), 16);
    // Its events have names. The next run must not meet it.
    CHECK(TerminateProcess(process[0], 0) && !WaitForSingleObject(process[0], 10000) && DeleteFileW(F), 17);
    ExitProcess(0);
}
