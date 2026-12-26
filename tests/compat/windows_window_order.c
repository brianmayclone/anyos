// SPDX-License-Identifier: MIT
// EnumWindows and GetWindow tell which window is in front of which.
// Exits with 0, or the number of the failed step.
typedef void *HWND;
typedef unsigned int UINT;
#ifdef _WIN64
typedef long long LPARAM;
#else
typedef long LPARAM;
#endif
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(UINT);
API(HWND) CreateWindowExA(UINT, const char *, const char *, UINT, int, int, int, int, HWND, HWND, HWND, void *);
API(int) DestroyWindow(HWND);
API(int) EnumWindows(int(__stdcall *)(HWND, LPARAM), LPARAM);
API(int) SetForegroundWindow(HWND);
API(HWND) GetForegroundWindow(void);
API(int) PeekMessageA(void *, HWND, UINT, UINT, UINT);
API(LPARAM) DispatchMessageA(const void *);
API(LPARAM) DefWindowProcA(HWND, UINT, LPARAM, LPARAM);
API(unsigned short) RegisterClassA(const void *);
typedef struct {
    UINT style;
    LPARAM(__stdcall *proc)(HWND, UINT, LPARAM, LPARAM);
    int class_extra, window_extra;
    void *instance, *icon, *cursor, *background;
    const char *menu, *name;
} WindowClass;
API(void) Sleep(UINT);
#ifdef _WIN64
API(LPARAM) SetWindowLongPtrA(HWND, int, LPARAM);
API(LPARAM) GetWindowLongPtrA(HWND, int);
#else
API(LPARAM) SetWindowLongA(HWND, int, LPARAM);
API(LPARAM) GetWindowLongA(HWND, int);
#define SetWindowLongPtrA SetWindowLongA
#define GetWindowLongPtrA GetWindowLongA
#endif
API(int) EnableWindow(HWND, int);
API(int) IsWindowEnabled(HWND);
enum { OVERLAPPED = 0x10cf0000, POPUP = 0x90000000, TOPMOST = 8 };

static HWND seen[16];
static int count;
static int __stdcall note(HWND h, LPARAM data) {
    (void)data;
    if (count < 16) seen[count++] = h;
    return 1;
}
static int place(HWND h) {
    for (int i = 0; i < count; ++i)
        if (seen[i] == h) return i;
    return 1000;
}
static int before(HWND a, HWND b) {
    count = 0;
    EnumWindows(note, 0);
    return place(a) < place(b) && place(b) < 1000;
}
static void pump(int rounds) {
    long long message[8];
    while (rounds--) {
        while (PeekMessageA(message, 0, 0, 0, 1)) DispatchMessageA(message);
        Sleep(10);
    }
}
// The desktop activates windows a little later.
static int becomes_before(HWND a, HWND b) {
    for (int i = 0; i < 100; ++i) {
        pump(3);
        if (before(a, b)) return 1;
    }
    return 0;
}
static HWND window(UINT extended, UINT style, int at, HWND owner) {
    return CreateWindowExA(extended, "WindowOrder", "Order", style, at, at, 300, 200, owner, 0, 0, 0);
}
static int test(void) {
    WindowClass type = {.proc = DefWindowProcA, .name = "WindowOrder"};
    if (!RegisterClassA(&type)) return 10;
    HWND first = window(0, OVERLAPPED, 60, 0);
    HWND second = window(0, OVERLAPPED, 100, 0);
    if (!first || !second) return 1;
    // The newer window is in front.
    if (!becomes_before(second, first)) return 2;
    SetForegroundWindow(first);
    pump(30);
    if (GetForegroundWindow() == first && !becomes_before(first, second)) return 3;
    // A window is always in front of its owner, also when that is active.
    HWND owned = window(0, POPUP, 80, first);
    if (!owned) return 4;
    pump(30);
    if (!before(owned, first)) return 5;
    SetForegroundWindow(first);
    pump(30);
    if (!before(owned, first)) return 6;
    // A topmost window stays in front of the active one.
    HWND top = window(TOPMOST, POPUP, 140, 0);
    if (!top) return 7;
    SetForegroundWindow(second);
    pump(30);
    if (!before(top, second) || !before(top, first)) return 8;
    DestroyWindow(top);
    // A window gets its owner later, through a hidden window in between.
    HWND between = window(0, 0, 0, 0);
    HWND dialog = window(0, 0x90c80000, 180, between);
    if (!between || !dialog) return 11;
    if (SetWindowLongPtrA(between, -8, (LPARAM)first) || GetWindowLongPtrA(between, -8) != (LPARAM)first) return 12;
    if (SetWindowLongPtrA(dialog, -8, (LPARAM)first) != (LPARAM)between) return 13;
    if (EnableWindow(first, 0) || IsWindowEnabled(first)) return 14;
    SetForegroundWindow(first);
    pump(30);
    if (!before(dialog, first)) return 15;
    if (!EnableWindow(first, 1) || !IsWindowEnabled(first)) return 16;
    if (SetWindowLongPtrA(dialog, -8, 0) != (LPARAM)first) return 17;
    DestroyWindow(dialog);
    DestroyWindow(between);
    DestroyWindow(owned);
    DestroyWindow(second);
    return DestroyWindow(first) ? 0 : 9;
}
void mainCRTStartup(void) {
    ExitProcess((UINT)test());
}
