// SPDX-License-Identifier: MIT
// The first Windows program has the search path of Windows and none of the
// variables of the anyOS program that started it. Exit 0, or the failing line.
#include <stdint.h>
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef uint16_t W;
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetEnvironmentVariableW(const W *, W *, U);
API W *CALL GetEnvironmentStringsW(void);
API U CALL SearchPathW(const W *, const W *, const W *, U, W *, W **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static W text[4096], found[260];

static int lower(int c) { return c >= 'A' && c <= 'Z' ? c | 32 : c; }
static int begins(const W *s, const char *with) {
    while (*with && lower(*s) == *with) ++s, ++with;
    return !*with;
}

void CALL start(void) {
    U n = GetEnvironmentVariableW(L"Path", text, 4096);
    CHECK(n > 0 && n < 4096 && begins(text, "c:\\windows\\system32;c:\\windows"));
    for (U i = 0; i < n; ++i) CHECK(text[i] != '/');
    CHECK(GetEnvironmentVariableW(L"PATHEXT", text, 4096) && begins(text, ".com;.exe;.bat;.cmd;"));
    CHECK(!GetEnvironmentVariableW(L"HOME", text, 4096));
    CHECK(!GetEnvironmentVariableW(L"SHELL", text, 4096));
    for (const W *entry = GetEnvironmentStringsW(); *entry; ++entry) {
        CHECK(!begins(entry, "wxe_env_") && !begins(entry, "term=") && !begins(entry, "anyos_"));
        while (*entry) ++entry;
    }
    CHECK(SearchPathW(0, L"kernel32.dll", 0, 260, found, 0) && begins(found, "c:\\windows\\"));
    ExitProcess(0);
}
