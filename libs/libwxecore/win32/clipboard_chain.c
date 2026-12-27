// SPDX-License-Identifier: MIT
// The old chain of clipboard viewers. The first window of the chain hears of
// changes and hands the message on. The chain covers this process; windows of
// other programs listen for themselves.
#include "dispatcher.h"
DISPATCH_IMPORT int __stdcall IsWindow(uintptr_t);
DISPATCH_IMPORT int __stdcall RemoveClipboardFormatListener(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
#ifdef _M_IX86
#define listen(window) wxe_call(0x172, window, 0, 0, 0)
#else
DISPATCH_IMPORT int AddClipboardFormatListener(uintptr_t);
#define listen AddClipboardFormatListener
#endif
// Marks a window for WM_DRAWCLIPBOARD instead of WM_CLIPBOARDUPDATE.
enum { WM_DRAWCLIPBOARD = 0x308, WM_CHANGECBCHAIN = 0x30d, INVALID_WINDOW = 1400 };
#define VIEWER 0x80000000u
static volatile uintptr_t first;

uintptr_t WIN(GetClipboardViewer, 0) GetClipboardViewer(void) {
    const uintptr_t h = first;
    return h && IsWindow(h) ? h : 0;
}
uintptr_t WIN(SetClipboardViewer, 4) SetClipboardViewer(uintptr_t h) {
    const uintptr_t before = GetClipboardViewer();
    if (!IsWindow(h)) {
        SetLastError(INVALID_WINDOW);
        return 0;
    }
    if (h != before) {
        if (before) RemoveClipboardFormatListener(before);
        if (!listen(h | VIEWER)) {
            if (before) listen(before | VIEWER);
            return 0;
        }
        first = h;
    }
    SetLastError(0);
    SendMessageW(h, WM_DRAWCLIPBOARD, 0, 0); // the new viewer shows what is there
    return h != before ? before : 0;
}
int WIN(ChangeClipboardChain, 8) ChangeClipboardChain(uintptr_t gone, uintptr_t next) {
    const uintptr_t h = GetClipboardViewer();
    if (!h) return 0;
    if (h != gone) return (int)SendMessageW(h, WM_CHANGECBCHAIN, gone, next);
    RemoveClipboardFormatListener(h);
    first = 0;
    if (next && IsWindow(next) && listen(next | VIEWER)) first = next;
    return 1;
}
