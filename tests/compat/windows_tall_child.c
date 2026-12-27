// SPDX-License-Identifier: MIT
// A child window may be far larger than the window around it, and a thread
// that does not own it may draw it. The picture must arrive as a whole: first
// the upper end is visible (green), after the move the lower end (blue).
// Exit code: 0, 1 without the windows, 2 if the thread could not draw, 3 if
// its picture was refused, 4 if it did not end in time.
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ uptr;
typedef __INTPTR_TYPE__ iptr;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { uptr window; u32 message; uptr wparam; iptr lparam; u32 time; int x, y; u32 more; } Message;
typedef struct {
    u32 style;
    iptr(STD *procedure)(uptr, u32, uptr, iptr);
    int extra, extra_window;
    uptr instance, icon, cursor, background;
    const u16 *menu, *name;
} Class;
API void STD ExitProcess(u32);
API uptr STD CreateThread(void *, uptr, u32(STD *)(void *), void *, u32, u32 *);
API u32 STD GetTickCount(void);
API u32 STD MsgWaitForMultipleObjects(u32, const uptr *, int, u32, u32);
API u16 STD RegisterClassW(const Class *);
API uptr STD CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uptr, uptr, uptr, void *);
API iptr STD DefWindowProcW(uptr, u32, uptr, iptr);
API int STD PeekMessageW(Message *, uptr, u32, u32, u32);
API iptr STD DispatchMessageW(const Message *);
API int STD MoveWindow(uptr, int, int, int, int, int);
API int STD ValidateRect(uptr, const Rect *);
API int STD GetSystemMetrics(int);
API uptr STD GetDC(uptr);
API int STD ReleaseDC(uptr, uptr);
API int STD FillRect(uptr, const Rect *, uptr);
API uptr STD CreateSolidBrush(u32);
API int STD GdiFlush(void);

enum { HEIGHT = 4000, LIMIT = 20000 };
static uptr child;
static int width;
static volatile u32 result = 4;

static iptr STD procedure(uptr window, u32 message, uptr wparam, iptr lparam) {
    if (message == 0x0f) return ValidateRect(window, (void *)0), 0; // only the thread draws
    if (message == 0x14) return 1;
    return DefWindowProcW(window, message, wparam, lparam);
}
static u32 STD draw(void *unused) {
    (void)unused;
    uptr dc = GetDC(child);
    Rect upper = {0, 0, width, HEIGHT / 2}, lower = {0, HEIGHT / 2, width, HEIGHT};
    if (!dc || !FillRect(dc, &upper, CreateSolidBrush(0x40a000)) || !FillRect(dc, &lower, CreateSolidBrush(0xc04000))) result = 2;
    else result = GdiFlush() ? 0 : 3;
    ReleaseDC(child, dc);
    return 0;
}
static void turn(u32 ms, uptr thread) {
    Message m;
    for (u32 start = GetTickCount(), gone; (gone = GetTickCount() - start) < ms;) {
        if (MsgWaitForMultipleObjects(thread != 0, &thread, 0, ms - gone, 0x4ff) == 0 && thread) return;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    }
}
void start(void) {
    static const u16 name[] = L"TallChild";
    Class c = {.procedure = procedure, .name = name};
    RegisterClassW(&c);
    uptr top = CreateWindowExW(0, name, L"Tall child", 0x12cf0000, 80, 80, 480, 360, 0, 0, 0, (void *)0);
    width = GetSystemMetrics(0);
    child = CreateWindowExW(0, name, (void *)0, 0x50000000, 0, 0, width, HEIGHT, top, 0, 0, (void *)0);
    if (!top || !child) ExitProcess(1);
    turn(500, 0);
    uptr thread = CreateThread((void *)0, 0, draw, (void *)0, 0, (void *)0);
    turn(LIMIT, thread);
    if (!result) {
        turn(3000, 0);
        MoveWindow(child, 0, 360 - HEIGHT, width, HEIGHT, 0);
        turn(3000, 0);
    }
    ExitProcess(result);
}
