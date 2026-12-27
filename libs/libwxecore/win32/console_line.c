// SPDX-License-Identifier: MIT
// ReadConsole: a line from the keyboard. The terminal lets the user edit it
// and ends it with LF, a program gets CR LF as from Windows.
#include "control_kit.h"
DISPATCH_IMPORT int __stdcall GetConsoleMode(uintptr_t, u32 *);
enum { NARROW_MOST = 2048 };
#ifdef _M_IX86
static u32 read_line(uintptr_t in, u16 *out, u32 count, u32 *done) { return wxe_call(0x211, in, (u32)out, count, (u32)done); }
#else
DISPATCH_IMPORT u32 WxeConsoleLine(uintptr_t, u16 *, u32, u32 *);
#define read_line WxeConsoleLine
#endif

int WIN(ReadConsoleW, 20) ReadConsoleW(uintptr_t in, u16 *out, u32 count, u32 *done, const void *control) {
    u32 mode, n = 0;
    (void)control;
    if (done) *done = 0;
    if (!out && count) return SetLastError(87), 0;
    if (!GetConsoleMode(in, &mode)) return SetLastError(6), 0; // a pipe or a file
    if (!read_line(in, out, count, &n)) return SetLastError(6), 0;
    if (done) *done = n;
    return 1;
}
int WIN(ReadConsoleA, 20) ReadConsoleA(uintptr_t in, char *out, u32 count, u32 *done, const void *control) {
    u32 n = 0;
    if (done) *done = 0;
    if (!out && count) return SetLastError(87), 0;
    // Longer lines come with the next call.
    u16 *text = allocate(NARROW_MOST * sizeof(u16));
    if (!text) return SetLastError(8), 0;
    int ok = ReadConsoleW(in, text, count < NARROW_MOST ? count : NARROW_MOST, &n, control);
    if (ok && n) {
        n = (u32)WideCharToMultiByte(1, 0, text, (int)n, out, (int)count, NULL, NULL); // CP_OEMCP
        if (!n) ok = 0;
        else if (done) *done = n;
    }
    release(text);
    return ok;
}
