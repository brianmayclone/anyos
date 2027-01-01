// SPDX-License-Identifier: MIT
// A child gets the handle of a file only if the program asked for that, and a
// folder opens only with FILE_FLAG_BACKUP_SEMANTICS. Runs on Windows as well.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef void *H;
#define API(t) __declspec(dllimport) t __stdcall
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
typedef struct { U size, attributes, flags, qos; void *security; H source; } Extended;
API(H) CreateFile2(const W *, U, U, U, Extended *);
API(int) GetHandleInformation(H, U *);
API(int) CloseHandle(H);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) DeleteFileW(const W *);
API(U) GetTempPathW(U, W *);
API(W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(H, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(U) GetFileSize(H, U *);
#define NONE ((H)(intptr_t)-1)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static struct { U size; void *list; int inherit; } yes = {sizeof yes, 0, 1}, no = {sizeof no, 0, 0};
static W temp[300], name[320], program[300], line[340];
static union { U size; uintptr_t all[16]; } startup;
static struct { H process, thread; U pid, tid; } child;
static U put(W *to, U at, const W *text) {
    while (*text) to[at++] = *text++;
    to[at] = 0;
    return at;
}
static U flag(H h) {
    U flags = 9;
    CHECK(h != NONE && GetHandleInformation(h, &flags));
    return flags;
}
// Whether a child finds the file of this size behind the number of the handle.
static U reaches(H h) {
    U at = put(line, 0, L"child ~"), code = 9;
    for (int shift = 28; shift >= 0; shift -= 4) line[at++] = 'A' + (((U)(uintptr_t)h >> shift) & 15);
    line[at] = 0;
    startup.size = sizeof(void *) == 8 ? 104 : 68;
    CHECK(CreateProcessW(program, line, 0, 0, 1, 0, 0, 0, &startup, &child));
    CHECK(!WaitForSingleObject(child.process, 20000) && GetExitCodeProcess(child.process, &code));
    CloseHandle(child.process);
    CloseHandle(child.thread);
    return code;
}

void start(void) {
    for (W *c = GetCommandLineW(); *c; ++c) {
        if (*c != '~') continue;
        U h = 0;
        for (int i = 1; i <= 8; ++i) h = h << 4 | (U)(c[i] - 'A');
        ExitProcess(GetFileSize((H)(uintptr_t)h, 0) == 7 ? 1 : 2);
    }
    U n = GetTempPathW(260, temp), done;
    CHECK(n && GetModuleFileNameW(0, program, 300));
    put(name, put(name, 0, temp), L"inherit2467.tmp");
    H made = CreateFileW(name, 0x40000000, 7, 0, 2, 0x80, 0);
    CHECK(flag(made) == 0 && WriteFile(made, "7 bytes", 7, &done, 0) && done == 7);
    H none = CreateFileW(name, 0x80000000, 7, 0, 3, 0, 0), not = CreateFileW(name, 0x80000000, 7, &no, 3, 0, 0);
    H asked = CreateFileW(name, 0x80000000, 7, &yes, 3, 0, 0), null = CreateFileW(L"NUL", 0xc0000000, 3, 0, 3, 0, 0);
    CHECK(flag(none) == 0 && flag(not) == 0 && flag(asked) == 1 && flag(null) == 0);
    Extended more = {sizeof more, 0x80, 0, 0, &yes, 0};
    H second = CreateFile2(name, 0x80000000, 7, 3, 0), third = CreateFile2(name, 0x80000000, 7, 3, &more);
    CHECK(flag(second) == 0 && flag(third) == 1);
    CHECK(reaches(asked) == 1);
    CHECK(reaches(none) == 2);
    CHECK(reaches(not) == 2);

    CHECK(CreateFileW(temp, 0x80000000, 7, 0, 3, 0, 0) == NONE && GetLastError() == 5);
    H folder = CreateFileW(temp, 0x80000000, 7, 0, 3, 0x02000000, 0);
    CHECK(flag(folder) == 0 && CloseHandle(folder));
    H all[] = {made, none, not, asked, null, second, third};
    for (U i = 0; i < sizeof all / sizeof *all; ++i) CHECK(CloseHandle(all[i]));
    CHECK(DeleteFileW(name));
    ExitProcess(0);
}
