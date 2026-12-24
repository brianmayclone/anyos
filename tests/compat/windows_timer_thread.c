// SPDX-License-Identifier: MIT
// Timers of a window may be set and stopped by every thread of the process.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { uintptr_t h; uint32_t msg; uintptr_t w, l; uint32_t time; int x, y; uint32_t extra; } Msg;
API(uintptr_t) CreateWindowExW(uint32_t, const uint16_t *, const uint16_t *, uint32_t, int, int, int, int,
                               uintptr_t, uintptr_t, uintptr_t, void *);
API(int) DestroyWindow(uintptr_t);
API(uintptr_t) SetTimer(uintptr_t, uintptr_t, uint32_t, void *);
API(int) KillTimer(uintptr_t, uintptr_t);
API(int) PeekMessageW(Msg *, uintptr_t, uint32_t, uint32_t, uint32_t);
API(int) GetMessageW(Msg *, uintptr_t, uint32_t, uint32_t);
API(uint32_t) GetTickCount(void);
API(uint32_t) GetLastError(void);
API(void) Sleep(uint32_t);
API(uintptr_t) CreateThread(void *, uintptr_t, uint32_t(__stdcall *)(void *), void *, uint32_t, uint32_t *);
API(uint32_t) WaitForSingleObject(uintptr_t, uint32_t);
API(int) GetExitCodeThread(uintptr_t, uint32_t *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { WM_TIMER = 0x113 };
static uintptr_t window;

static uint32_t __stdcall start(void *delay) {
    Sleep((uint32_t)(uintptr_t)delay);
    if (SetTimer(window, 7, 20, 0) != 7) return 1;
    // The messages go to the thread of the window, not to this one.
    Msg m;
    Sleep(100);
    return PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, 1) ? 2 : 0;
}
static uint32_t __stdcall stop(void *unused) {
    (void)unused;
    if (!KillTimer(window, 7)) return 1;
    return KillTimer(window, 7) ? 2 : 0; // it is gone now
}
static void join(uintptr_t thread) {
    uint32_t code = 99;
    CHECK(thread && WaitForSingleObject(thread, 5000) == 0);
    CHECK(GetExitCodeThread(thread, &code) && code == 0);
}

void mainCRTStartup(void) {
    static const uint16_t class[] = {'S', 'T', 'A', 'T', 'I', 'C', 0};
    Msg m;
    window = CreateWindowExW(0, class, class, 0, 0, 0, 10, 10, (uintptr_t)-3, 0, 0, 0); // message-only
    CHECK(window);
    // This thread already waits when the other one sets the timer.
    uintptr_t thread = CreateThread(0, 0, start, (void *)50, 0, 0);
    do CHECK(GetMessageW(&m, 0, 0, 0) == 1);
    while (m.msg != WM_TIMER);
    CHECK(m.h == window && m.w == 7);
    join(thread);
    join(CreateThread(0, 0, stop, 0, 0, 0));
    while (PeekMessageW(&m, 0, 0, 0, 1)) {}
    Sleep(80);
    CHECK(!PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, 1));
    // The same identifier from both threads is one timer.
    CHECK(SetTimer(window, 7, 100000, 0) == 7);
    join(CreateThread(0, 0, start, 0, 0, 0));
    CHECK(PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, 1) && m.w == 7);
    CHECK(KillTimer(window, 7) && !KillTimer(window, 7));
    CHECK(DestroyWindow(window));
    CHECK(!SetTimer(window, 7, 20, 0));
    CHECK(GetLastError() == 1400);
    ExitProcess(0);
}
