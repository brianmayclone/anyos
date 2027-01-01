// SPDX-License-Identifier: MIT
// A program hands constants that it has never touched to a pipe, a named pipe
// and a mailslot, and reads them back into memory that is untouched as well.
// The exit code is the line of the first failed check.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(int) CreatePipe(H *, H *, void *, U);
API(H) CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API(H) CreateMailslotW(const W *, U, U, void *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) CloseHandle(H);
API(__declspec(noreturn) void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
#define BAD (~(H)0)
enum { SHORT = 1000, LONG = 20000, ROOM = 65536 };

// A large section without tables of the loader is read on first access. The
// blocks are 1 MiB apart, so none brings the page of another one along.
#define T16 "anyOS cold data."
#define T256 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16 T16
#define T4K T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256 T256
#define T64K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K T4K
#define T1M T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K T64K
__attribute__((section(".cold"), aligned(4096))) static const char source[6][1 << 20] = {T1M, T1M, T1M, T1M, T1M, T1M};
__attribute__((aligned(4096))) static volatile char target[6][ROOM];

static void pass(H out, H in, int i, U size) {
    U n = 0;
    // Across the border of two pages.
    const char *from = source[i] + 16 * 1000;
    CHECK(WriteFile(out, from, size, &n, 0) && n == size);
    U got = 0;
    while (got < size) {
        CHECK(ReadFile(in, (char *)target[i] + got, ROOM - got, &n, 0) && n);
        got += n;
    }
    CHECK(got == size);
    for (U k = 0; k < size; ++k) CHECK(target[i][k] == T16[k % 16]);
}

void mainCRTStartup(void) {
    H in, out;
    CHECK(CreatePipe(&in, &out, 0, ROOM));
    pass(out, in, 0, SHORT);
    // Nobody reads meanwhile, so no more than a small pipe holds.
    pass(out, in, 1, 4096);
    CHECK(CloseHandle(in) && CloseHandle(out));

    static const W pipe[] = L"\\\\.\\pipe\\anyos-cold-writes";
    in = CreateNamedPipeW(pipe, 3, 0, 1, ROOM, ROOM, 0, 0);
    CHECK(in != BAD);
    out = CreateFileW(pipe, 0xc0000000u, 0, 0, 3, 0, 0);
    CHECK(out != BAD);
    pass(out, in, 2, SHORT);
    pass(out, in, 3, LONG);
    CHECK(CloseHandle(out) && CloseHandle(in));

    static const W slot[] = L"\\\\.\\mailslot\\anyos-cold-writes";
    in = CreateMailslotW(slot, 0, 5000, 0);
    CHECK(in != BAD);
    out = CreateFileW(slot, 0x40000000, 3, 0, 3, 0, 0);
    CHECK(out != BAD);
    pass(out, in, 4, SHORT);
    pass(out, in, 5, LONG);
    CHECK(CloseHandle(out) && CloseHandle(in));
    ExitProcess(0);
}
