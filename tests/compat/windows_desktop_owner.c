// SPDX-License-Identifier: MIT
// The desktop owns nothing. A main window that names it as its owner is as
// independent as any other: it has no owner, and it gets the keyboard when a
// window in front of it closes, although another program was in front before.
// Exit code: 0, 1 without the windows, 2 if the new window has an owner, 3 if
// it stays behind, 4 or 5 if a later change of the owner is wrong.
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ uptr;
typedef __INTPTR_TYPE__ iptr;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { uptr window; u32 message; uptr wparam; iptr lparam; u32 time; int x, y; u32 more; } Message;
typedef struct {
    u32 style;
    iptr(STD *procedure)(uptr, u32, uptr, iptr);
    int extra, extra_window;
    uptr instance, icon, cursor, background;
    const u16 *menu, *name;
} Class;
API void STD ExitProcess(u32);
API u32 STD GetTickCount(void);
API u32 STD MsgWaitForMultipleObjects(u32, const uptr *, int, u32, u32);
API u16 STD RegisterClassW(const Class *);
API uptr STD CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, uptr, uptr, uptr, void *);
API iptr STD DefWindowProcW(uptr, u32, uptr, iptr);
API int STD PeekMessageW(Message *, uptr, u32, u32, u32);
API iptr STD DispatchMessageW(const Message *);
API int STD ShowWindow(uptr, int);
API int STD DestroyWindow(uptr);
API uptr STD GetDesktopWindow(void);
API uptr STD GetForegroundWindow(void);
API uptr STD GetWindow(uptr, u32);
#ifdef _WIN64
API iptr STD SetWindowLongPtrW(uptr, int, iptr);
#else
#define SetWindowLongPtrW SetWindowLongW
API iptr STD SetWindowLongW(uptr, int, iptr);
#endif
enum { OWNER = 4, HWNDPARENT = -8 };

static iptr STD procedure(uptr window, u32 message, uptr wparam, iptr lparam) {
    if (message == 0x83 && wparam) return 0; // the program draws its own frame
    return DefWindowProcW(window, message, wparam, lparam);
}
static void turn(u32 ms) {
    Message m;
    for (u32 start = GetTickCount(), gone; (gone = GetTickCount() - start) < ms;) {
        MsgWaitForMultipleObjects(0, (void *)0, 0, ms - gone, 0x4ff);
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    }
}
void start(void) {
    static const u16 name[] = L"DesktopOwner";
    Class c = {.procedure = procedure, .name = name};
    RegisterClassW(&c);
    uptr splash = CreateWindowExW(0x88, name, L"Splash", 0x80000000, 300, 200, 300, 200, 0, 0, 0, (void *)0);
    uptr main = CreateWindowExW(0, name, L"Main", 0x02cf0000, 120, 90, 600, 420, GetDesktopWindow(), 0, 0, (void *)0);
    if (!splash || !main) ExitProcess(1);
    if (GetWindow(main, OWNER)) ExitProcess(2);
    ShowWindow(main, 5);
    turn(700);
    ShowWindow(splash, 5);
    turn(1000);
    DestroyWindow(splash);
    turn(1500);
    if (GetForegroundWindow() != main) ExitProcess(3);
    uptr other = CreateWindowExW(0, name, L"Other", 0x00cf0000, 0, 0, 200, 150, 0, 0, 0, (void *)0);
    SetWindowLongPtrW(other, HWNDPARENT, (iptr)main);
    if (GetWindow(other, OWNER) != main) ExitProcess(4);
    SetWindowLongPtrW(other, HWNDPARENT, (iptr)GetDesktopWindow());
    if (GetWindow(other, OWNER)) ExitProcess(5);
    ExitProcess(0);
}
