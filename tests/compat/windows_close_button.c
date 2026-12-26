// SPDX-License-Identifier: MIT
// The close button sends WM_SYSCOMMAND with SC_CLOSE, and DefWindowProc turns
// it into WM_CLOSE. Click the button of the window; the program ends with 0.
// The first click is refused by the program. Built for both widths.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#ifdef _M_IX86
#define CALL __stdcall
#else
#define CALL
#endif
typedef struct { U style; H (CALL *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; U pad; } Msg;
#define API __declspec(dllimport)
API H CALL GetModuleHandleA(const char *);
API CALL __declspec(noreturn) void ExitProcess(U);
API void CALL Sleep(U);
API W CALL RegisterClassW(const Class *);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H CALL DefWindowProcW(H, U, H, H);
API H CALL SendMessageW(H, U, H, H);
API int CALL PeekMessageW(Msg *, H, U, U, U);
API H CALL DispatchMessageW(const Msg *);
API int CALL IsWindow(H);
API int CALL SetWindowTextW(H, const W *);

static unsigned commands, closes, refuse = 1;
static H CALL proc(H h, U m, H w, H l) {
    if (m == 0x112 && (w & 0xfff0) == 0xf060) {
        ++commands;
        if (refuse) return 0;
    }
    if (m == 0x10) ++closes;
    return DefWindowProcW(h, m, w, l);
}
void mainCRTStartup(void) {
    static const W name[] = {'c', 'l', 'o', 0}, again[] = {'a', 'g', 'a', 'i', 'n', 0};
    Class c = {.proc = proc, .inst = GetModuleHandleA(0), .name = name};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, 0x10cf0000, 100, 100, 400, 300, 0, 0, c.inst, 0);
    if (!h) ExitProcess(2);
    // A message of the program itself is no command.
    refuse = 0;
    H other = CreateWindowExW(0, name, name, 0x00cf0000, 0, 0, 90, 90, 0, 0, c.inst, 0);
    SendMessageW(other, 0x10, 0, 0);
    if (IsWindow(other) || commands || closes != 1) ExitProcess(3);
    other = CreateWindowExW(0, name, name, 0x00cf0000, 0, 0, 90, 90, 0, 0, c.inst, 0);
    SendMessageW(other, 0x112, 0xf060, 0);
    if (IsWindow(other) || commands != 1 || closes != 2) ExitProcess(4);
    refuse = 1, commands = closes = 0;
    Msg m;
    for (int i = 0; i < 12000 && IsWindow(h); ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        if (refuse && commands) {
            if (closes || !IsWindow(h)) ExitProcess(5);
            refuse = 0;
            SetWindowTextW(h, again);
        }
        Sleep(10);
    }
    ExitProcess(IsWindow(h) ? 6 : commands != 2 ? 7 : closes != 1 ? 8 : 0);
}
