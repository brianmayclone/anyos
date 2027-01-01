// SPDX-License-Identifier: MIT
// CreatePipe makes a pipe of the size that it is asked for. One thread writes
// that much before it reads, so the test stands still if the pipe is smaller.
// WriteFile writes everything, also in pieces that the kernel can take.
// The exit code is the line of the first failed check.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(int) CreatePipe(H *, H *, void *, U);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) CloseHandle(H);
API(__declspec(noreturn) void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { MOST = 1 << 20 };
static unsigned char from[MOST], to[MOST];

void mainCRTStartup(void) {
    static const struct { U asked, written; } cases[] = {
        {0, 4096}, {1, 4096}, {5000, 5000}, {65536, 65536}, {MOST, MOST},
        // More than we give. The pipe exists all the same.
        {0xffffffffu, MOST},
    };
    for (U i = 0; i < MOST; ++i) from[i] = (unsigned char)(i * 7 + (i >> 8));
    for (U c = 0; c < sizeof cases / sizeof *cases; ++c) {
        H in, out;
        U n = 0, got = 0;
        CHECK(CreatePipe(&in, &out, 0, cases[c].asked));
        CHECK(WriteFile(out, from, cases[c].written, &n, 0) && n == cases[c].written);
        CHECK(CloseHandle(out));
        while (ReadFile(in, to + got, MOST - got, &n, 0) && n) got += n;
        CHECK(got == cases[c].written && CloseHandle(in));
        for (U i = 0; i < got; ++i) {
            CHECK(to[i] == from[i]);
            to[i] = 0;
        }
    }
    ExitProcess(0);
}
