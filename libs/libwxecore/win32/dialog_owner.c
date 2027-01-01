// SPDX-License-Identifier: MIT
// The window that a file dialog belongs to, for PE32 and PE32+. The desktop
// shows the dialog for a top-level window of the calling thread. A program may
// also ask from a thread without any window, as GTK does for a window of its
// main thread. Such a thread gets a window of one pixel for that time, and the
// real owner takes no input until the dialog has gone.
#include "dialog_owner.h"
#include "file_hook.h"
#include "dispatcher.h"
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
DISPATCH_IMPORT int __stdcall GetSystemMetrics(int);
DISPATCH_IMPORT int __stdcall GetWindowRect(uintptr_t, int *);
uintptr_t __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uintptr_t, uintptr_t, uintptr_t, void *);
int __stdcall DestroyWindow(uintptr_t);
uintptr_t __stdcall GetAncestor(uintptr_t, u32);
u32 __stdcall GetWindowThreadProcessId(uintptr_t, u32 *);
int __stdcall EnumThreadWindows(u32, int (__stdcall *)(uintptr_t, intptr_t), intptr_t);
int __stdcall EnableWindow(uintptr_t, int);
int __stdcall IsWindowEnabled(uintptr_t);
int __stdcall SetForegroundWindow(uintptr_t);
enum { GA_ROOT = 2, WS_EX_TOOLWINDOW = 0x80 };
#define WS_POPUP_VISIBLE 0x90000000u

static int __stdcall found(uintptr_t window, intptr_t any) {
    *(uintptr_t *)any = window;
    return 0;
}
uintptr_t wxe_dialog_owner(uintptr_t owner, DialogOwner *d) {
    d->helper = d->locked = 0;
    const u32 thread = GetCurrentThreadId();
    const uintptr_t top = owner ? GetAncestor(owner, GA_ROOT) : 0;
    if (top && GetWindowThreadProcessId(top, NULL) == thread) return top;
    if (!top) {
        uintptr_t any = 0;
        EnumThreadWindows(thread, found, (intptr_t)&any);
        if (any) return 0; // the desktop takes the newest window of the thread
    }
    // The desktop centers the dialog on this window, and so covers it. It has
    // to be visible, because a hidden one has no place on the desktop yet.
    int r[4] = {0, 0, GetSystemMetrics(0), GetSystemMetrics(1)};
    if (top) GetWindowRect(top, r);
    d->helper = CreateWindowExW(WS_EX_TOOLWINDOW, L"STATIC", NULL, WS_POPUP_VISIBLE, (r[0] + r[2]) / 2, (r[1] + r[3]) / 2, 1, 1, 0, 0, 0, NULL);
    if (d->helper && top && IsWindowEnabled(top)) {
        d->locked = top;
        EnableWindow(top, 0);
    }
    return d->helper;
}
void wxe_dialog_owner_done(const DialogOwner *d) {
    // First the owner, otherwise the desktop would activate another program.
    if (d->locked) EnableWindow(d->locked, 1);
    if (d->helper) DestroyWindow(d->helper);
    if (d->locked) SetForegroundWindow(d->locked);
}

#ifndef _M_IX86
DISPATCH_IMPORT int WxeOpenFileNameW(void *);
DISPATCH_IMPORT int WxeSaveFileNameW(void *);
DISPATCH_IMPORT u32 WxeDialogError(void);
static u32 choose_error;
static int choose(void *request, int (*dialog)(void *)) {
    uintptr_t *owner = (uintptr_t *)request + 1; // OPENFILENAMEW.hwndOwner
    if (!request) {
        choose_error = 1; // CDERR_STRUCTSIZE
        return 0;
    }
    const uintptr_t asked = *owner;
    DialogOwner d;
    *owner = wxe_dialog_owner(asked, &d);
    enum { FLAGS = 24, HOOK = 15 }; // OPENFILENAMEW in units of 4 and 8 bytes
    FileHook hook;
    const int whole = *(const u32 *)request >= 136;
    wxe_file_hook_start(&hook, request, whole ? ((const u32 *)request)[FLAGS] : 0,
                        whole ? (FileHookProc)((const uintptr_t *)request)[HOOK] : NULL, *owner);
    int chosen;
    do chosen = dialog(request);
    while (chosen && !wxe_file_hook_accepts(&hook));
    // The desktop keeps the error with the windows of the thread, which may
    // only have the helper.
    choose_error = chosen ? 0 : WxeDialogError();
    wxe_file_hook_end(&hook);
    *owner = asked;
    wxe_dialog_owner_done(&d);
    return chosen;
}
int WIN(GetOpenFileNameW, 4) GetOpenFileNameW(void *request) { return choose(request, WxeOpenFileNameW); }
int WIN(GetSaveFileNameW, 4) GetSaveFileNameW(void *request) { return choose(request, WxeSaveFileNameW); }
u32 WIN(CommDlgExtendedError, 0) CommDlgExtendedError(void) { return choose_error; }
#endif
