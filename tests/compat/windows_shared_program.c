// SPDX-License-Identifier: MIT
// Processes of one program share the pages that they do not change. What one
// of them writes stays its own, and a replaced file runs with its new bytes.
// The exit code is the line of the first failed check.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(U) GetModuleFileNameW(H, W *, U);
API(W *) GetCommandLineW(void);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(int) GlobalMemoryStatusEx(void *);
API(int) CopyFileW(const W *, const W *, int);
API(int) DeleteFileW(const W *);
API(U) GetTempPathW(U, W *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) SetFilePointerEx(H, int64_t, int64_t *, U);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) CloseHandle(H);
API(H) GetModuleHandleW(const W *);
API(__declspec(noreturn) void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { CHILDREN = 4, SIZE = 48 << 20 };

// Writable and not zero, so it is in the file and loaded at once.
__attribute__((section(".bulk"))) volatile unsigned char bulk[SIZE] = {1, [SIZE - 1] = 2};
static volatile U own = 5;
// The mark is found in the file by its first two words.
static volatile const U mark[3] = {0x6b72616d, 0x3157a9c4, 40};

typedef struct { H process, thread; U ids[2]; } Process;
static Process run(const W *program, W letter) {
    static struct { U size, pad; W *text[3]; U numbers[8]; uint16_t show, more; void *data; H handles[3]; } startup;
    W line[] = {'t', ' ', letter, 0};
    Process p;
    startup.size = sizeof startup;
    CHECK(CreateProcessW(program, line, 0, 0, 0, 0, 0, 0, &startup, &p));
    return p;
}
static U finish(Process p) {
    U code = 0;
    CHECK(!WaitForSingleObject(p.process, 60000) && GetExitCodeProcess(p.process, &code));
    CloseHandle(p.process), CloseHandle(p.thread);
    return code;
}
static uint64_t available(void) {
    struct { U size, load; uint64_t values[7]; } memory = {.size = sizeof memory};
    CHECK(GlobalMemoryStatusEx(&memory));
    return memory.values[1];
}
static H event(const W *name) {
    const H h = CreateEventW(0, 1, 0, name);
    CHECK(h);
    return h;
}
static void child(W letter) {
    if (letter == 'm') ExitProcess(mark[2]);
    CHECK(own == 5 && bulk[0] == 1 && bulk[SIZE - 1] == 2 && bulk[SIZE / 2] == 0);
    W name[] = L"anyos-shared-program-0";
    name[21] = letter;
    own = letter, bulk[4096] = (unsigned char)letter;
    CHECK(SetEvent(event(name)));
    CHECK(!WaitForSingleObject(event(L"anyos-shared-program-go"), 60000));
    CHECK(own == letter && bulk[4096] == (unsigned char)letter);
    ExitProcess(0);
}

static void replaced(const W *self) {
    static W copy[600];
    static unsigned char part[65536];
    U n = GetTempPathW(500, copy), done;
    CHECK(n && n < 500);
    for (const W *p = L"anyos-shared-program.exe"; (copy[n++] = *p++);) {}
    CHECK(CopyFileW(self, copy, 0));
    CHECK(finish(run(copy, 'm')) == 40);
    const H file = CreateFileW(copy, 0xc0000000u, 0, 0, 3, 0, 0);
    CHECK(file + 1);
    int64_t at = 0;
    for (int found = 0; !found;) {
        CHECK(ReadFile(file, part, sizeof part, &done, 0) && done >= 12);
        for (U i = 0; i + 12 <= done && !found; i += 4) {
            const U *words = (const U *)(part + i);
            if (words[0] == mark[0] && words[1] == mark[1]) at += i + 8, found = 1;
        }
        // The linker may have put it across two parts.
        if (found) break;
        at += done - 8;
        CHECK(SetFilePointerEx(file, at, 0, 0));
    }
    const U changed = 41;
    CHECK(SetFilePointerEx(file, at, 0, 0) && WriteFile(file, &changed, 4, &done, 0) && done == 4 && CloseHandle(file));
    CHECK(finish(run(copy, 'm')) == 41);
    CHECK(DeleteFileW(copy));
}

void mainCRTStartup(void) {
    static W self[600];
    const W *line = GetCommandLineW();
    if (line[0] == 't' && line[1] == ' ') child(line[2]);
    CHECK(GetModuleFileNameW(0, self, 600));
#ifdef BASE
    CHECK(GetModuleHandleW(0) == BASE);
#endif
    CHECK(bulk[0] == 1);
    const H go = event(L"anyos-shared-program-go");
    Process children[CHILDREN];
    H ready[CHILDREN];
    const uint64_t before = available();
    for (U i = 0; i < CHILDREN; ++i) {
        W name[] = L"anyos-shared-program-0";
        name[21] = (W)('a' + i);
        ready[i] = event(name);
        children[i] = run(self, (W)('a' + i));
    }
    for (U i = 0; i < CHILDREN; ++i) CHECK(!WaitForSingleObject(ready[i], 60000));
    const uint64_t after = available();
    CHECK(own == 5 && bulk[4096] == 0);
    CHECK(SetEvent(go));
    for (U i = 0; i < CHILDREN; ++i) CHECK(!finish(children[i]));
    replaced(self);
    // Without sharing the children need more than four times this size.
    CHECK(before < after || before - after < 2ull * SIZE);
    ExitProcess(0);
}
