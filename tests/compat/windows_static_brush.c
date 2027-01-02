// SPDX-License-Identifier: MIT
// On a 1024x768 desktop at 100%, the blue stripe at y=140 must be covered
// by orange at x=260 and remain blue at x=480. Press a key after capture.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
typedef struct {
    U style;
    H (*proc)(H, U, H, H);
    int cls_extra, win_extra;
    H instance, icon, cursor, background;
    const W *menu, *name;
} Class;

#define API __declspec(dllimport)
API void ExitProcess(U);
API H GetModuleHandleW(const W *);
API int GetClassInfoW(H, const W *, Class *);
API H CallWindowProcW(H (*)(H, U, H, H), H, U, H, H);
API W RegisterClassW(const Class *);
API H DefWindowProcW(H, U, H, H);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int ShowWindow(H, int);
API int UpdateWindow(H);
API H BeginPaint(H, void *);
API int EndPaint(H, const void *);
API int FillRect(H, const int *, H);
API H CreateSolidBrush(U);
API H GetStockObject(int);
API int SetBkMode(H, int);
API U SetTextColor(H, U);
API int GetMessageW(void *, H, U, U);
API H DispatchMessageW(const void *);
API H SetTimer(H, H, U, void *);

enum { WM_PAINT = 15, WM_KEYDOWN = 0x100, WM_TIMER = 0x113, WM_CTLCOLORSTATIC = 0x138 };
static H solid, stripe, left, right;
static U seen;

static H (*base)(H, U, H, H);
static H label(H h, U msg, H w, H l) {
    return CallWindowProcW(base, h, msg, w, l);
}

static H frame(H hwnd, U msg, H w, H l) {
    if (msg == WM_CTLCOLORSTATIC && l && (l == left || l == right)) {
        seen |= l == left ? 1 : 2;
        SetBkMode(w, 1); // TRANSPARENT text over the selected brush
        if (l == right) SetTextColor(w, 0x002010e0); // RGB e01020 over the blue stripe
        return l == left ? solid : GetStockObject(5); // NULL_BRUSH
    }
    if (msg == WM_PAINT) {
        H paint[10];
        H dc = BeginPaint(hwnd, paint);
        int area[] = {0, 0, 440, 100}, line[] = {0, 38, 440, 43};
        FillRect(dc, area, GetStockObject(0));
        FillRect(dc, line, stripe);
        EndPaint(hwnd, paint);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, w, l);
}

void mainCRTStartup(void) {
    static Class cls;
    cls.proc = frame;
    cls.name = L"BrushFrame";
    cls.instance = GetModuleHandleW(0);
    solid = CreateSolidBrush(0x004090ff); // RGB ff9040
    stripe = CreateSolidBrush(0x00ff6020); // RGB 2060ff
    if (!solid || !stripe || !RegisterClassW(&cls)) ExitProcess(1);
    H h = CreateWindowExW(0, cls.name, L"Static brushes", 0x80000000, 100, 100, 440, 100, 0, 0, cls.instance, 0);
    if (!h) ExitProcess(2);
    // A derived class still receives the native static background.
    Class derived = {0};
    if (!GetClassInfoW(0, L"STATIC", &derived)) ExitProcess(5);
    base = derived.proc;
    derived.proc = label;
    derived.name = L"BrushLabel";
    derived.instance = cls.instance;
    if (!RegisterClassW(&derived)) ExitProcess(6);
    // WS_CHILD | WS_VISIBLE | SS_LEFTNOWORDWRAP
    left = CreateWindowExW(0, derived.name, L"Solid", 0x5000000c, 20, 30, 180, 40, h, 1, cls.instance, 0);
    right = CreateWindowExW(0, L"STATIC", L"Hollow", 0x5000000c, 240, 30, 180, 40, h, 2, cls.instance, 0);
    if (!left || !right) ExitProcess(3);
    ShowWindow(h, 5);
    UpdateWindow(h);
    SetTimer(h, 1, 30000, 0);
    struct { H hwnd; U msg; H rest[5]; } m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.msg == WM_KEYDOWN || m.msg == WM_TIMER) break;
        DispatchMessageW(&m);
    }
    ExitProcess(seen == 3 ? 0 : 4);
}
