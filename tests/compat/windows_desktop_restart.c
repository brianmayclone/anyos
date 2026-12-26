// SPDX-License-Identifier: MIT
// Threads that wait for window messages in every way while the desktop ends,
// docs/wxe/waiting.md. The program never ends on its own. Whoever runs it ends
// the desktop and checks that the program and its window host are gone.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API(t) __declspec(dllimport) t __stdcall
typedef struct { H h; U m; H w; intptr_t l; U time; int x, y; } Msg;
typedef struct {
    U size, style; intptr_t(__stdcall *proc)(H, U, H, intptr_t);
    int extra, window_extra; H instance, icon, cursor, brush; const W *menu, *name; H small;
} Class;
API(void) Sleep(U);
API(H) CreateThread(void *, H, U(__stdcall *)(void *), void *, U, U *);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(void) ExitProcess(U);
API(uint16_t) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(int) GetMessageW(Msg *, H, U, U);
API(int) PeekMessageW(Msg *, H, U, U, U);
API(intptr_t) DispatchMessageW(const Msg *);
API(intptr_t) SendMessageW(H, U, H, intptr_t);
API(U) MsgWaitForMultipleObjects(U, const H *, int, U, U);

enum { NEVER_ANSWERED = 0x8001 }; // WM_APP + 1
static const W name[] = u"desktop-restart";
static volatile H first;
static volatile U ready;

static void say(const char *s) {
    U n = 0;
    while (s[n]) ++n;
    WriteFile(GetStdHandle((U)-11), s, n, &n, 0);
}
static intptr_t __stdcall proc(H h, U m, H w, intptr_t l) {
    if (m == NEVER_ANSWERED) for (;;) Sleep(1000);
    return DefWindowProcW(h, m, w, l);
}
static H window(int x) {
    H h = CreateWindowExW(0, name, name, 0x10cf0000, x, 120, 260, 160, 0, 0, 0, 0);
    if (!h) say("no window\r\n"), ExitProcess(1);
    return h;
}
static void loop(void) {
    Msg m;
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
}
// Waits in MsgWaitForMultipleObjects
static U __stdcall objects(void *unused) {
    (void)unused;
    window(340);
    __sync_fetch_and_add(&ready, 1);
    for (Msg m;;) {
        MsgWaitForMultipleObjects(0, 0, 0, 0xffffffff, 0x4ff);
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    }
}
// Its window takes a message and never answers it
static U __stdcall busy(void *unused) {
    (void)unused;
    first = window(620);
    loop();
    return 0;
}
// Waits in SendMessage for that answer
static U __stdcall sender(void *unused) {
    (void)unused;
    while (!first) Sleep(10);
    __sync_fetch_and_add(&ready, 1);
    SendMessageW(first, NEVER_ANSWERED, 0, 0);
    return 0;
}
void start(void) {
    Class c = {.size = sizeof c, .proc = proc, .brush = 6, .name = name};
    RegisterClassExW(&c);
    window(60);
    CreateThread(0, 0, objects, 0, 0, 0);
    CreateThread(0, 0, busy, 0, 0, 0);
    CreateThread(0, 0, sender, 0, 0, 0);
    while (ready < 2) Sleep(10);
    say("desktop-restart: waiting\r\n");
    loop();
    ExitProcess(2);
}
