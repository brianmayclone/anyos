// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef H (*Hook)(int, H, H);
typedef struct { H hwnd; U msg; H w, l; U rest[4]; } Msg;
typedef struct { H l, w; U msg; H hwnd; } Cwp;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API U GetCurrentThreadId(void);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogIndirectParamW(H, const void *, H, H (*)(H,U,H,H), H);
API int DestroyWindow(H);
API H SetWindowsHookExW(int, Hook, H, U);
API H SetWindowsHookExA(int, Hook, H, U);
API int UnhookWindowsHookEx(H);
API H CallNextHookEx(H, int, H, H);
API H SendMessageW(H,U,H,H);
API int PostMessageW(H,U,H,H);
API int PeekMessageW(Msg *,H,U,U,U);
static H dialog, second;
static volatile U order;
static H proc(H h, U msg, H w, H l) {
    (void)h; (void)w; (void)l;
    if (msg == 0x4010) order = order * 10 + 3;
    return 0;
}
static H get(int code, H w, H l) {
    Msg *m = (Msg *)l;
    if (code || w != 1 || m->msg != 0x4020) ExitProcess(10);
    m->w = 42;
    return CallNextHookEx(0, code, w, l);
}
static H key(int code, H w, H l) {
    if (code || w != 65 || l != 1) ExitProcess(11);
    order = order * 10 + 4;
    return 1;
}
static H first(int code, H w, H l) {
    Cwp *m = (Cwp *)l;
    if (m->msg == 0x4010) {
        if (code || !w || m->hwnd != dialog || m->w != 123 || m->l != 456) ExitProcess(12);
        order = order * 10 + 2;
    }
    return CallNextHookEx(0, code, w, l);
}
static H newest(int code, H w, H l) {
    if (((Cwp *)l)->msg == 0x4010) {
        order = order * 10 + 1;
        if (!UnhookWindowsHookEx(second)) ExitProcess(13);
        SendMessageW(dialog, 0x4011, 0, 0);
    }
    return CallNextHookEx(0, code, w, l);
}
void mainCRTStartup(void) {
    static const uint16_t classic[] = {0, 0x8000, 0, 0, 0, 0, 0, 100, 60, 0, 0, 0};
    U tid = GetCurrentThreadId();
    dialog = CreateDialogIndirectParamW(GetModuleHandleA(0), classic, 0, proc, 0);
    if (!dialog || SetWindowsHookExW(2,key,0,0) || SetWindowsHookExW(2,key,0,tid+1)) ExitProcess(1);
    H a = SetWindowsHookExA(4, first, 0, tid);
    second = SetWindowsHookExW(4, newest, 0, tid);
    if (!a || !second) ExitProcess(2);
    SendMessageW(dialog, 0x4010, 123, 456);
    if (order != 123 || UnhookWindowsHookEx(second) || !UnhookWindowsHookEx(a)) ExitProcess(3);
    H b = SetWindowsHookExW(2, key, 0, tid);
    H c = SetWindowsHookExW(3, get, 0, tid);
    if (!b || !c || !PostMessageW(0,0x100,65,1) || !PostMessageW(0,0x4020,0,0)) ExitProcess(4);
    Msg m;
    if (!PeekMessageW(&m,UINTPTR_MAX,0,0,1) || m.w != 42 || order != 1234) ExitProcess(5);
    if (!UnhookWindowsHookEx(b) || !UnhookWindowsHookEx(c) || !DestroyWindow(dialog)) ExitProcess(6);
    ExitProcess(0);
}
