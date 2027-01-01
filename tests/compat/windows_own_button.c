// SPDX-License-Identifier: MIT
// Two buttons that the program draws in WM_PAINT, as Windows Forms does. The
// left one draws only its middle in red: the rest has the color of a button
// (COLOR_BTNFACE), nothing may be violet. The right one is all red. The window
// stays for eight seconds, take a picture. The exit code is 0 or a line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef H(C *Proc)(H, U, H, H);
typedef struct {
    U style;
    Proc proc;
    int cls, wnd;
    H inst, icon, cursor, brush;
    const void *menu, *name;
} WC;
typedef struct { H h; U m; H w, l; U time; int x, y; } Message;
API void C ExitProcess(U);
API void C Sleep(U);
API H C GetModuleHandleW(const W *);
API int C GetClassInfoW(H, const void *, WC *);
API W C RegisterClassW(const WC *);
API H C CreateWindowExW(U, const void *, const void *, U, int, int, int, int, H, H, H, void *);
API H C CallWindowProcW(Proc, H, U, H, H);
API H C DefWindowProcW(H, U, H, H);
API int C PeekMessageW(Message *, H, U, U, U);
API H C DispatchMessageW(const Message *);
API int C GetClientRect(H, int *);
API H C CreateSolidBrush(U);
API H C SelectObject(H, H);
API int C PatBlt(H, int, int, int, int, U);
#define K(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static Proc base;
static H whole;
static int drawn;
static H C button(H h, U m, H w, H l) {
    if (m != 15 || !w) return CallWindowProcW(base, h, m, w, l);
    int r[4];
    const int edge = h == whole ? 0 : 12;
    K(GetClientRect(h, r));
    SelectObject(w, CreateSolidBrush(0x0000ff));
    K(PatBlt(w, edge, edge, r[2] - 2 * edge, r[3] - 2 * edge, 0xf00021)); // PATCOPY
    ++drawn;
    return 0;
}
void mainCRTStartup(void) {
    H me = GetModuleHandleW(0);
    WC c = {.proc = DefWindowProcW, .inst = me, .brush = 6, .name = L"OwnPage"}, b = {0};
    K(RegisterClassW(&c) && GetClassInfoW(0, L"BUTTON", &b));
    base = b.proc;
    b.proc = button, b.inst = me, b.name = L"OwnButton";
    K(RegisterClassW(&b));
    H top = CreateWindowExW(0, L"OwnPage", L"Own buttons", 0x10cf0000, 100, 100, 420, 200, 0, 0, me, 0);
    K(top && CreateWindowExW(0, L"OwnButton", L"Middle", 0x5000000b, 20, 30, 160, 80, top, 1, me, 0));
    whole = CreateWindowExW(0, L"OwnButton", L"Whole", 0x5000000b, 210, 30, 160, 80, top, 2, me, 0);
    K(whole);
    for (int i = 0; i < 400; ++i) {
        Message m;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(20);
    }
    K(drawn >= 2);
    ExitProcess(0);
}
