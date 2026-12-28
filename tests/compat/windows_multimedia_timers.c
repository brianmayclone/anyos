// SPDX-License-Identifier: MIT
// timeSetEvent of winmm.dll: periodic and single timers, events instead of
// functions, a pointer as user value; and shfolder.dll, the old home of
// SHGetFolderPath. The exit code is the line of the failed check. PE32 and PE32+.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API void __stdcall Sleep(U);
API H __stdcall CreateEventW(const void *, int, int, const void *);
API U __stdcall WaitForSingleObject(H, U);
API int __stdcall PulseEvent(H);
API U __stdcall timeSetEvent(U, U, H, H, U);
API U __stdcall timeKillEvent(U);
API U __stdcall SHGetFolderPathA(H, int, H, U, char *);
API U __stdcall SHGetFolderPathW(H, int, H, U, uint16_t *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static volatile U ticks, timer;
static void __stdcall tick(U id, U message, H user, H a, H b) {
    if (user == (H)&ticks && !message && !a && !b) ++ticks;
    timer = id;
}

void __stdcall start(void) {
    // Periodic, ended together with a call that still runs
    U id = timeSetEvent(5, 1, (H)tick, (H)&ticks, 1 | 0x100);
    CHECK(id);
    for (int i = 0; i < 400 && ticks < 10; ++i) Sleep(5);
    CHECK(ticks >= 10 && timer == id);
    CHECK(!timeKillEvent(id) && timeKillEvent(id) == 97);
    U seen = ticks;
    Sleep(50);
    CHECK(ticks == seen);
    // Once
    CHECK(timeSetEvent(1, 0, (H)tick, (H)&ticks, 0));
    for (int i = 0; i < 400 && ticks == seen; ++i) Sleep(5);
    Sleep(30);
    CHECK(ticks == seen + 1);
    // An event
    H event = CreateEventW(NULL, 0, 0, NULL);
    CHECK((id = timeSetEvent(5, 0, event, 0, 1 | 0x10)) != 0);
    CHECK(!WaitForSingleObject(event, 2000) && !WaitForSingleObject(event, 2000) && !timeKillEvent(id));
    Sleep(20);
    WaitForSingleObject(event, 0);
    CHECK(PulseEvent(event) && WaitForSingleObject(event, 0) == 258);
    CHECK(!timeSetEvent(0, 0, event, 0, 0x10) && !timeSetEvent(5, 0, 0, 0, 0));

    static char narrow[260];
    static uint16_t wide[260];
    CHECK(!SHGetFolderPathA(0, 0x1c, 0, 0, narrow) && !SHGetFolderPathW(0, 0x1c, 0, 0, wide));
    CHECK(narrow[1] == ':' && narrow[2] == '\\');
    for (int i = 0;; ++i) {
        CHECK(narrow[i] == (char)wide[i]);
        if (!narrow[i]) break;
    }
    ExitProcess(0);
}
