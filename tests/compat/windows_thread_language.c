// SPDX-License-Identifier: MIT
// The language of a thread for texts: the user's one until the thread chooses,
// and apart from other threads. Installers made with Inno Setup ask for it.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API W GetThreadUILanguage(void);
API W SetThreadUILanguage(W);
API W GetUserDefaultUILanguage(void);
API int EnumCalendarInfoW(int(__stdcall *)(const W *), U, U, U);
API uintptr_t CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(uintptr_t, U);
API int GetExitCodeThread(uintptr_t, U *);
API U GetLastError(void);
API void SetLastError(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static U __stdcall other(void *unused) {
    (void)unused;
    return GetThreadUILanguage();
}
static U calls, first;
static int __stdcall each(const W *text) {
    ++calls;
    first = text[0];
    return 1;
}

void mainCRTStartup(void) {
    const W user = GetUserDefaultUILanguage();
    SetLastError(77);
    CHECK(user && GetThreadUILanguage() == user && GetLastError() == 77);
    CHECK(SetThreadUILanguage(0) == user);
    CHECK(SetThreadUILanguage(0x410) == 0x410 && GetThreadUILanguage() == 0x410);
    CHECK(SetThreadUILanguage(0) == 0x410 && GetLastError() == 77);
    // An unknown language changes nothing.
    CHECK(SetThreadUILanguage(0x3fff) != 0x3fff && GetLastError() == 87 && GetThreadUILanguage() == 0x410);
    U code = 0;
    const uintptr_t thread = CreateThread(0, 0, other, 0, 0, 0);
    CHECK(thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code) && code == user);
    // The name of January in every calendar, and in the Gregorian one.
    CHECK(EnumCalendarInfoW(each, 0x409, ~0u, 0x15) && calls == 1 && first == 'J');
    CHECK(EnumCalendarInfoW(each, 0x409, 1, 0x15) && calls == 2 && first == 'J');
    CHECK(!EnumCalendarInfoW(0, 0x409, 1, 0x15) && GetLastError() == 87);
    ExitProcess(0);
}
