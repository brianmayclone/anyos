// SPDX-License-Identifier: MIT
// NetWkstaGetInfo and GetGeoInfoW, which setup programs ask about the computer.
// Needs no input. The exit code is the line of the first failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { U platform; W *computer, *group; U major, minor; W *root; U users; } Info;
API(void) ExitProcess(U);
API(int) GetComputerNameW(W *, U *);
API(U) GetLastError(void);
API(int) GetGeoInfoW(int, U, W *, int, W);
API(U) NetWkstaGetInfo(const W *, U, Info **);
API(U) NetApiBufferFree(void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
void start(void) {
    W name[64], text[8] = {0};
    U n = 64;
    CHECK(GetComputerNameW(name, &n) && n);
    for (U level = 100; level <= 102; ++level) {
        Info *info = 0;
        CHECK(!NetWkstaGetInfo(level == 101 ? name : 0, level, &info) && info);
        CHECK(info->platform == 500 && info->major == 10 && !info->minor);
        CHECK(same(info->computer, name) && *info->group);
        CHECK(level < 101 || !*info->root);
        CHECK(level < 102 || info->users);
        CHECK(!NetApiBufferFree(info));
    }
    Info *none = (void *)1;
    CHECK(NetWkstaGetInfo(0, 99, &none) == 124 && !none && NetWkstaGetInfo(0, 100, 0) == 87);
    CHECK(NetWkstaGetInfo(L"no-such-computer", 100, &none) == 53 && !none);
    CHECK(GetGeoInfoW(94, 4, 0, 0, 0) == 3 && GetGeoInfoW(94, 4, text, 8, 0) == 3 && same(text, L"DE"));
    CHECK(!GetGeoInfoW(94, 5, text, 3, 0) && GetLastError() == 122);
    ExitProcess(0);
}
