// SPDX-License-Identifier: MIT
// Hooks around the life of a window, the way MFC attaches its objects.
// Exits with 0. build-pe-cbt.sh builds it for x64, build-pe-cbt32.sh for x86.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#ifdef _M_IX86
#define CALL __stdcall
#define SetWindowLongPtrW SetWindowLongW
#else
#define CALL
#endif
typedef H (CALL *Hook)(int, H, H);
typedef H (CALL *Proc)(H, U, H, H);
typedef struct { void *parameter; H module, menu, parent; int cy, cx, y, x; U style; const W *title, *cls; U ex; } Create;
typedef struct { const Create *create; H after; } Announce;
typedef struct { H result, l, w; U msg; H hwnd; } Returned;
typedef struct { H hwnd; U msg; H w, l; U rest[4]; } Msg;
typedef struct { U style; Proc proc; int a, b; H instance, icon, cursor, brush; const W *menu, *name; } Class;
#define API __declspec(dllimport)
API H CALL GetModuleHandleA(const char *);
API U CALL GetCurrentThreadId(void);
API __declspec(noreturn) void CALL ExitProcess(U);
API W CALL RegisterClassW(const Class *);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H CALL DefWindowProcW(H, U, H, H);
API int CALL DestroyWindow(H);
API int CALL IsWindow(H);
API H CALL SetFocus(H);
API H CALL GetFocus(void);
API H CALL SetWindowLongPtrW(H, int, H);
API H CALL CallWindowProcW(H, H, U, H, H);
API H CALL SetWindowsHookExW(int, Hook, H, U);
API int CALL UnhookWindowsHookEx(H);
API H CALL CallNextHookEx(H, int, H, H);
API int CALL CallMsgFilterW(Msg *, int);
API H CALL SendMessageW(H, U, H, H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static U created, own, replaced, returned, filtered, edits;
static int refuse;
static H original;
#ifdef _M_IX86
static H control;
static U subclassed;
#endif
static H CALL plain(H h, U m, H w, H l) {
    if (m == 0x81) ++own;
    return DefWindowProcW(h, m, w, l);
}
static H CALL substitute(H h, U m, H w, H l) {
    if (m == 0x81) ++replaced;
    return CallWindowProcW(original, h, m, w, l);
}
#ifdef _M_IX86
static H CALL subclass(H h, U m, H w, H l) {
    if (m == 0x81) ++subclassed;
    return CallWindowProcW(control, h, m, w, l);
}
#endif
static H CALL cbt(int code, H w, H l) {
    if (code == refuse) return 1;
    if (code == 3) {
        const Create *c = ((const Announce *)l)->create;
        CHECK(50, IsWindow(w) && c->cx == 200 && c->cy == 100);
        ++created;
        if (c->style & 0x40000000) ++edits;
#ifdef _M_IX86
        if (c->menu == 7) control = SetWindowLongPtrW(w, -4, (H)subclass);
#endif
        else if (c->parameter == &created) original = SetWindowLongPtrW(w, -4, (H)substitute);
    }
    return CallNextHookEx(0, code, w, l);
}
static H CALL after(int code, H w, H l) {
    const Returned *r = (const Returned *)l;
    if (!code && r->msg == 0x4100 && r->w == 7) returned = 1 + (U)r->result;
    return CallNextHookEx(0, code, w, l);
}
static H CALL filter(int code, H w, H l) {
    (void)w;
    filtered = (U)code + ((Msg *)l)->msg;
    return 1;
}
void mainCRTStartup(void) {
    static const W name[] = L"cbt probe";
    H self = GetModuleHandleA(0);
    U tid = GetCurrentThreadId();
    Class cls = {0, plain, 0, 0, self, 0, 0, 0, 0, name};
    CHECK(1, RegisterClassW(&cls));
    H hook = SetWindowsHookExW(5, cbt, 0, tid);
    CHECK(2, hook);
    H top = CreateWindowExW(0, name, name, 0x00cf0000, 0, 0, 200, 100, 0, 0, self, &created);
    CHECK(3, top && created == 1 && replaced == 1 && own == 1 && original);
    H edit = CreateWindowExW(0, L"EDIT", L"", 0x50000000, 0, 0, 200, 100, top, 5, self, 0);
    CHECK(4, edit && created == 2 && edits == 1);
#ifdef _M_IX86 // x64 has no procedure for the controls of the desktop yet
    H tab = CreateWindowExW(0, L"SysTabControl32", L"", 0x50000000, 0, 0, 200, 100, top, 7, self, 0);
    CHECK(14, tab && created == 3 && control && subclassed == 1 && IsWindow(tab));
#endif
    refuse = 3;
    CHECK(5, !CreateWindowExW(0, name, name, 0x00cf0000, 0, 0, 200, 100, 0, 0, self, 0) && own == 1);
    CHECK(6, !CreateWindowExW(0, L"EDIT", L"", 0x50000000, 0, 0, 200, 100, top, 6, self, 0));
    refuse = 4;
    CHECK(7, !DestroyWindow(top) && IsWindow(top) && IsWindow(edit));
    refuse = 0;
    CHECK(8, UnhookWindowsHookEx(hook) && !UnhookWindowsHookEx(hook));
    hook = SetWindowsHookExW(12, after, 0, tid);
    SendMessageW(top, 0x4100, 7, 0);
    CHECK(9, hook && returned == 1 && UnhookWindowsHookEx(hook));
    Msg msg = {top, 0x4000, 0, 0, {0}};
    CHECK(10, !CallMsgFilterW(&msg, 2));
    hook = SetWindowsHookExW(-1, filter, 0, tid);
    CHECK(11, hook && CallMsgFilterW(&msg, 2) && filtered == 0x4002 && UnhookWindowsHookEx(hook));
    CHECK(12, !SetWindowsHookExW(5, cbt, 0, 0) && !SetWindowsHookExW(5, cbt, 0, tid + 1));
    CHECK(13, DestroyWindow(top) && !IsWindow(top));
    ExitProcess(0);
}
