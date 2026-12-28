// SPDX-License-Identifier: MIT
// Kernel32 terminal adapters. Only the raw operations enter ntdll.
// The shared implementation owns the screen, input queue and title.
#include "dispatcher.h"
#include "console_exports.h"

typedef uint8_t u8;
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// Reuse the same keyboard scan table as user32 for INPUT_RECORDs.
// Only MapVirtualKeyW is reachable from console_input.c.
extern int queue_button(int);
#include "keynames32.h"

__attribute__((dllimport)) int WxeGetConsoleScreenBufferInfo(uintptr_t, void *);
__attribute__((dllimport)) u32 WxeReadConsoleW(uintptr_t, u16 *, u32, u32 *);
int WxeConsoleScreen(uintptr_t console, void *screen) {
    return WxeGetConsoleScreenBufferInfo(console, screen);
}
u32 WxeConsoleLine(uintptr_t console, u16 *out, u32 count, u32 *done) {
    return WxeReadConsoleW(console, out, count, done);
}

// The names that console_events.c knows from the x64 libraries.
int CloseHandle(DispatchHandle);
int WxeCloseHandle(DispatchHandle handle) { return CloseHandle(handle); }

// Both the terminal input stream and output sequences use UTF-8.
u32 GetConsoleCP(void) { return 65001; }
u32 GetConsoleOutputCP(void) { return 65001; }

u32 GetConsoleTitleW(u16 *, u32);
int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
u32 GetConsoleTitleA(char *out, u32 room) {
    if (!out || !room) return fail(87);
    u16 title[512];
    u32 count = GetConsoleTitleW(title, 512);
    out[0] = 0;
    if (!count) return 0;
    // The title APIs use the process ANSI code page, unlike WriteConsoleA.
    int n = WideCharToMultiByte(0, 0, title, (int)count + 1, out,
                                room > INT32_MAX ? INT32_MAX : (int)room, NULL, NULL);
    return n > 0 ? (u32)n - 1 : 0;
}
