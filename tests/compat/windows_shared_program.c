// SPDX-License-Identifier: MIT
// Processes of one program share the pages that they do not change. What one
// of them writes stays its own, and a replaced file runs with its new bytes.
// A program that is renamed or overwritten while it runs goes on as it was.
// shared-admin.exe beside this one wants an administrator: run the test with
// an ordinary account. The exit code is the line of the first failed check.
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
API(U) GetLastError(void);
API(U) GetFileAttributesW(const W *);
API(int) MoveFileExW(const W *, const W *, U);
API(int) VirtualProtect(void *, H, U, U *);
API(int) FlushInstructionCache(H, const void *, H);
API(__declspec(noreturn) void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { CHILDREN = 4, SIZE = 48 << 20 };

// Writable and not zero, so it is in the file and loaded at once.
__attribute__((section(".bulk"))) volatile unsigned char bulk[SIZE] = {1, [SIZE - 1] = 2};
static volatile U own = 5;
// The mark is found in the file by its first two words.
static volatile const U mark[3] = {0x6b72616d, 0x3157a9c4, 40};

// Code that nobody touches at the start, so it may still be in the file. The
// two words in front of it are found in the file, this source has their
// complement. They are followed by mov eax, 77 and ret.
__asm__(".section .far,\"xr\"\n.fill 300000,1,0xcc\n.balign 16\n.long 0x2f81d3a6, 0x6e09b75c\n"
        ".globl far_code\nfar_code: .byte 0xb8, 77, 0, 0, 0, 0xc3\n.fill 300000,1,0xcc\n.text\n");
extern U far_code(void);
static const volatile U far_mark[2] = {~0x2f81d3a6u, ~0x6e09b75cu};
// Changed in place by the children.
__asm__(".text\n.balign 4096\n.globl near_code\nnear_code: .byte 0xb8, 7, 0, 0, 0, 0xc3\n.balign 4096, 0xcc\n");
extern U near_code(void);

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
    if (letter == 'f') ExitProcess(far_code());
    if (letter == 'w') {
        CHECK(SetEvent(event(L"anyos-shared-program-w")));
        CHECK(!WaitForSingleObject(event(L"anyos-shared-program-on"), 60000));
        ExitProcess(far_code());
    }
    CHECK(own == 5 && bulk[0] == 1 && bulk[SIZE - 1] == 2 && bulk[SIZE / 2] == 0);
    W name[] = L"anyos-shared-program-0";
    name[21] = letter;
    own = letter, bulk[4096] = (unsigned char)letter;
    U old;
    CHECK(near_code() == 7 && VirtualProtect((void *)near_code, 6, 0x40, &old));
    ((volatile unsigned char *)near_code)[1] = (unsigned char)letter;
    CHECK(VirtualProtect((void *)near_code, 6, old, &old) && FlushInstructionCache((H)-1, (void *)near_code, 6));
    CHECK(SetEvent(event(name)));
    CHECK(!WaitForSingleObject(event(L"anyos-shared-program-go"), 60000));
    CHECK(own == letter && bulk[4096] == (unsigned char)letter && near_code() == letter);
    ExitProcess(0);
}

static U append(W *to, U n, const W *p) {
    while ((to[n] = *p++)) ++n;
    return n;
}
// Writes VALUE behind the two words in the file. False if it cannot be opened.
static int patch(const W *path, U first, U second, int behind, unsigned char value) {
    static unsigned char part[65536];
    U done;
    const H file = CreateFileW(path, 0xc0000000u, 7, 0, 3, 0, 0);
    if (!(file + 1)) return 0;
    for (int64_t at = 0;; at += done - 8) {
        CHECK(SetFilePointerEx(file, at, 0, 0) && ReadFile(file, part, sizeof part, &done, 0) && done >= 12);
        for (U i = 0; i + 12 <= done; i += 4) {
            const U *words = (const U *)(part + i);
            if (words[0] != first || words[1] != second) continue;
            CHECK(SetFilePointerEx(file, at + i + 8 + behind, 0, 0) && WriteFile(file, &value, 1, &done, 0) && done == 1);
            CHECK(CloseHandle(file));
            return 1;
        }
    }
}
static int patch_far(const W *path, unsigned char value) { return patch(path, ~far_mark[0], ~far_mark[1], 1, value); }

static void replaced(const W *self) {
    static W copy[600], moved[600];
    U n = GetTempPathW(500, copy);
    CHECK(n && n < 500 && GetTempPathW(500, moved) == n);
    append(copy, n, L"anyos-shared-program.exe");
    append(moved, n, L"anyos-shared-program.old");
    DeleteFileW(moved);
    CHECK(CopyFileW(self, copy, 0));
    CHECK(finish(run(copy, 'm')) == 40);
    CHECK(patch(copy, mark[0], mark[1], 0, 41));
    CHECK(finish(run(copy, 'm')) == 41);

    // Updaters rename a running program and put the new one in its place.
    const H ready = event(L"anyos-shared-program-w"), on = event(L"anyos-shared-program-on");
    const Process old = run(copy, 'w');
    CHECK(!WaitForSingleObject(ready, 60000));
    // Windows refuses to overwrite it. If not, the process keeps what it had.
    if (!patch_far(copy, 79)) CHECK(GetLastError() == 32 || GetLastError() == 5);
    CHECK(MoveFileExW(copy, moved, 0));
    CHECK(CopyFileW(self, copy, 0) && patch_far(copy, 78));
    CHECK(finish(run(copy, 'f')) == 78);
    CHECK(SetEvent(on) && finish(old) == 77);
    CHECK(finish(run(copy, 'f')) == 78);
    CHECK(DeleteFileW(copy) && DeleteFileW(moved));
}

// The second start finds the image in memory. Both have to be refused.
static void administrator(const W *self) {
    static W path[700];
    U n = append(path, 0, self);
    while (n && path[n - 1] != '\\') --n;
    append(path, n, L"shared-admin.exe");
    CHECK(GetFileAttributesW(path) != 0xffffffffu);
    for (U i = 0; i < 2; ++i) {
        static struct { U size, pad; W *text[3]; U numbers[8]; uint16_t show, more; void *data; H handles[3]; } startup;
        W line[] = L"t m";
        Process p;
        startup.size = sizeof startup;
        CHECK(!CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, &startup, &p) && GetLastError() == 740);
    }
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
    CHECK(own == 5 && bulk[4096] == 0 && near_code() == 7);
    CHECK(SetEvent(go));
    for (U i = 0; i < CHILDREN; ++i) CHECK(!finish(children[i]));
    replaced(self);
    administrator(self);
    // Without sharing the children need more than four times this size.
    CHECK(before < after || before - after < 2ull * SIZE);
    ExitProcess(0);
}
