// SPDX-License-Identifier: MIT
// A message-only window has a position and a size, and any thread may ask.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
API(uintptr_t) CreateWindowExW(uint32_t, const uint16_t *, const uint16_t *, uint32_t, int, int, int, int,
                               uintptr_t, uintptr_t, uintptr_t, void *);
API(int) DestroyWindow(uintptr_t);
API(int) GetWindowRect(uintptr_t, int *);
API(int) GetClientRect(uintptr_t, int *);
API(int) ClientToScreen(uintptr_t, int *);
API(int) ScreenToClient(uintptr_t, int *);
API(uintptr_t) LoadCursorW(uintptr_t, const uint16_t *);
API(uintptr_t) CreateThread(void *, uintptr_t, uint32_t(__stdcall *)(void *), void *, uint32_t, uint32_t *);
API(uint32_t) WaitForSingleObject(uintptr_t, uint32_t);
API(int) GetExitCodeThread(uintptr_t, uint32_t *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
static const uint16_t name[] = {'S', 'T', 'A', 'T', 'I', 'C', 0};
static uintptr_t window;

static uint32_t __stdcall ask(void *unused) {
    (void)unused;
    int r[4] = {9, 9, 9, 9}, p[2] = {1, 2};
    if (!GetWindowRect(window, r) || r[0] != 30 || r[1] != 40) return 1;
    if (!GetClientRect(window, r) || r[0] || r[1]) return 2;
    if (!ClientToScreen(window, p) || p[0] < 31 || p[1] < 42) return 3;
    return 0;
}

void mainCRTStartup(void) {
    int r[4] = {9, 9, 9, 9}, p[2] = {5, 6};
    // The usual sink of a framework: no size at all.
    window = CreateWindowExW(0, name, name, 0, 0, 0, 0, 0, (uintptr_t)-3, 0, 0, 0);
    CHECK(window);
    CHECK(GetWindowRect(window, r) && r[2] >= r[0] && r[3] >= r[1]);
    r[0] = r[1] = 9;
    CHECK(GetClientRect(window, r) && !r[0] && !r[1]);
    CHECK(ClientToScreen(window, p) && ScreenToClient(window, p) && p[0] == 5 && p[1] == 6);
    CHECK(DestroyWindow(window));
    CHECK(!GetWindowRect(window, r));
    window = CreateWindowExW(0, name, name, 0x80000000u, 30, 40, 200, 100, (uintptr_t)-3, 0, 0, 0);
    CHECK(window && GetWindowRect(window, r));
    CHECK(r[0] == 30 && r[1] == 40 && r[2] == 230 && r[3] == 140);
    uint32_t code = 99;
    uintptr_t thread = CreateThread(0, 0, ask, 0, 0, 0);
    CHECK(thread && WaitForSingleObject(thread, 5000) == 0 && GetExitCodeThread(thread, &code));
    CHECK(code == 0);
    CHECK(DestroyWindow(window));
    // Every pointer of the system, including those of panning.
    static const uint16_t cursors[] = {32512, 32513, 32514, 32515, 32516, 32631, 32642, 32643, 32644, 32645,
                                       32646, 32648, 32649, 32650, 32651, 32652, 32653, 32654, 32655, 32656,
                                       32657, 32658, 32659, 32660, 32661, 32662, 32663};
    for (unsigned i = 0; i < sizeof cursors / sizeof *cursors; ++i)
        CHECK(LoadCursorW(0, (const uint16_t *)(uintptr_t)cursors[i]));
    CHECK(!LoadCursorW(0, (const uint16_t *)(uintptr_t)32700));
    ExitProcess(0);
}
