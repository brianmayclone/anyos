// SPDX-License-Identifier: MIT
// AllocConsole and its counterparts. The console is a Terminal window that
// becomes the standard input and output of the program.
#include "dispatcher.h"
#include "console.h"
#ifdef _M_IX86
static u32 WxeConsoleOpen(void) { return wxe_call(0x217, 0, 0, 0, 0); }
static u32 WxeConsoleClose(void) { return wxe_call(0x218, 0, 0, 0, 0); }
static u32 WxeConsoleProcesses(u32 *list, u32 room) { return wxe_call(0x328, U(list), room, 0, 0); }
uintptr_t __stdcall GetModuleHandleW(const u16 *);
#define FIRST_HANDLE(i) (i)
#else
DISPATCH_IMPORT u32 WxeConsoleOpen(void); // an error code
DISPATCH_IMPORT u32 WxeConsoleClose(void);
DISPATCH_IMPORT u32 WxeConsoleProcesses(u32 *, u32);
DISPATCH_IMPORT uintptr_t GetModuleHandleW(const u16 *);
#define FIRST_HANDLE(i) ((uintptr_t)(intptr_t)(-10 - (i)))
#endif
DISPATCH_IMPORT int __stdcall SetStdHandle(u32, uintptr_t);
int __stdcall GetConsoleScreenBufferInfo(uintptr_t, void *);
enum { SHARED, OWN, NONE }; // SHARED: that of the terminal it was started in
static u32 state;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
int wxe_own_console(void) { return __atomic_load_n(&state, __ATOMIC_ACQUIRE) == OWN; }

// Programs with windows have no console on Windows, although WXE shows what
// they print in the terminal they were started in.
static int console_program(void) {
    const unsigned char *image = (const unsigned char *)GetModuleHandleW(0);
    const unsigned char *header = image + *(const u32 *)(image + 0x3c);
    return *(const u16 *)(header + 0x5c) == 3; // IMAGE_SUBSYSTEM_WINDOWS_CUI
}

int WIN(AllocConsole, 0) AllocConsole(void) {
    u32 now = __atomic_load_n(&state, __ATOMIC_ACQUIRE);
    if (now == OWN || (now == SHARED && console_program())) return fail(5);
    u32 error = WxeConsoleOpen();
    if (error) return fail(error);
    for (int i = 0; i < 3; ++i) SetStdHandle((u32)(-10 - i), FIRST_HANDLE(i));
    __atomic_store_n(&state, OWN, __ATOMIC_RELEASE);
    return 1;
}
int WIN(FreeConsole, 0) FreeConsole(void) {
    u32 before = __atomic_exchange_n(&state, NONE, __ATOMIC_ACQ_REL);
    // Also the window that came with the process. Without one nothing happens.
    if (before != NONE) WxeConsoleClose();
    return before == NONE ? fail(87) : 1;
}
// Without enough room for all of them the list stays as it is.
u32 WIN(GetConsoleProcessList, 8) GetConsoleProcessList(u32 *list, u32 room) {
    if (!list || !room) return (u32)fail(87);
    if (__atomic_load_n(&state, __ATOMIC_ACQUIRE) == NONE) return (u32)fail(6);
    u32 count = WxeConsoleProcesses(list, room);
    return count ? count : (u32)fail(998);
}
// The font of the Terminal at its normal size. Its cells are 8 by 17 pixels.
typedef struct { u32 bytes, index; short width, height; u32 family, weight; u16 face[32]; } ConsoleFont;
int WIN(GetCurrentConsoleFontEx, 12) GetCurrentConsoleFontEx(uintptr_t output, int maximized, ConsoleFont *font) {
    static const u16 face[] = u"JetBrains Mono";
    unsigned char screen[24];
    (void)maximized;
    if (!font || font->bytes != sizeof *font) return fail(87);
    if (!GetConsoleScreenBufferInfo(output, screen)) return 0;
    *font = (ConsoleFont){.bytes = sizeof *font, .width = 8, .height = 17, .family = 54, .weight = 400};
    for (u32 i = 0; face[i]; ++i) font->face[i] = face[i]; // family: TrueType, fixed width
    return 1;
}
int WIN(AttachConsole, 4) AttachConsole(u32 process) {
    if (process != UINT32_MAX) return fail(6);
    u32 none = NONE;
    return __atomic_compare_exchange_n(&state, &none, SHARED, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE) || fail(5);
}
