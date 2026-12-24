// SPDX-License-Identifier: MIT
// The desktop is a window like any other to a program that asks about it.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Hwnd;
API(Hwnd) GetDesktopWindow(void);
API(Hwnd) CreateWindowExW(uint32_t, const uint16_t *, const uint16_t *, uint32_t, int, int, int, int,
                          Hwnd, uintptr_t, uintptr_t, void *);
API(int) DestroyWindow(Hwnd);
API(int) IsWindow(Hwnd);
API(int) IsWindowVisible(Hwnd);
API(int) IsWindowEnabled(Hwnd);
API(int) IsIconic(Hwnd);
API(int) IsZoomed(Hwnd);
API(int) IsChild(Hwnd, Hwnd);
API(int) GetWindowRect(Hwnd, int *);
API(int) GetClientRect(Hwnd, int *);
API(int) GetSystemMetrics(int);
API(int) GetWindowLongW(Hwnd, int);
API(Hwnd) GetAncestor(Hwnd, uint32_t);
API(Hwnd) GetParent(Hwnd);
API(Hwnd) GetWindow(Hwnd, uint32_t);
API(Hwnd) GetTopWindow(Hwnd);
API(int) GetClassNameW(Hwnd, uint16_t *, int);
API(uint32_t) GetWindowThreadProcessId(Hwnd, uint32_t *);
API(int) MapWindowPoints(Hwnd, Hwnd, int *, uint32_t);
API(uintptr_t) MonitorFromWindow(Hwnd, uint32_t);
API(uint32_t) GetDpiForWindow(Hwnd);
API(uintptr_t) GetStdHandle(uint32_t);
API(int) WriteFile(uintptr_t, const void *, uint32_t, uint32_t *, void *);
API(void) ExitProcess(unsigned);
static unsigned failed;
static void check(int ok, const char *name) {
    uint32_t n = 0, done;
    if (ok) return;
    ++failed;
    while (name[n]) ++n;
    WriteFile(GetStdHandle(-11), "FAIL ", 5, &done, 0);
    WriteFile(GetStdHandle(-11), name, n, &done, 0);
    WriteFile(GetStdHandle(-11), "\r\n", 2, &done, 0);
}
#define CHECK(x) check(!!(x), #x)

void mainCRTStartup(void) {
    static const uint16_t name[] = {'S', 'T', 'A', 'T', 'I', 'C', 0};
    static const uint16_t desktop_class[] = {'#', '3', '2', '7', '6', '9', 0};
    Hwnd desktop = GetDesktopWindow();
    uint16_t text[32] = {0};
    int r[4] = {1, 1, 1, 1}, p[2] = {7, 8};
    uint32_t pid = 0;
    CHECK(desktop);
    CHECK(IsWindow(desktop));
    CHECK(IsWindowVisible(desktop));
    CHECK(IsWindowEnabled(desktop));
    CHECK(!IsIconic(desktop));
    CHECK(!IsZoomed(desktop));
    CHECK(GetWindowRect(desktop, r) && !r[0] && !r[1] && r[2] == GetSystemMetrics(0) && r[3] == GetSystemMetrics(1));
    r[2] = 0;
    CHECK(GetClientRect(desktop, r) && !r[0] && !r[1] && r[2] == GetSystemMetrics(0) && r[3] == GetSystemMetrics(1));
    CHECK(GetWindowLongW(desktop, -16) & 0x10000000); // WS_VISIBLE
    CHECK(!(GetWindowLongW(desktop, -16) & 0x40000000)); // no WS_CHILD
    CHECK(!GetParent(desktop));
    CHECK(!GetAncestor(desktop, 1)); // GA_PARENT
    CHECK(!GetWindow(desktop, 4));   // GW_OWNER
    CHECK(GetClassNameW(desktop, text, 32) == 6);
    for (int i = 0; i < 7; ++i)
        if (text[i] != desktop_class[i]) { CHECK(!"class name #32769"); break; }
    CHECK(GetWindowThreadProcessId(desktop, &pid));
    CHECK(MonitorFromWindow(desktop, 0));
    CHECK(GetDpiForWindow(desktop) >= 96);
    // Its children are the top-level windows.
    Hwnd own = CreateWindowExW(0, name, name, 0x90000000u, 50, 60, 200, 100, 0, 0, 0, 0);
    CHECK(own);
    CHECK(GetWindow(desktop, 5)); // GW_CHILD
    CHECK(GetTopWindow(desktop));
    CHECK(GetTopWindow(0));
    CHECK(GetAncestor(own, 1) == desktop);
    CHECK(MapWindowPoints(desktop, 0, p, 1) == 0 && p[0] == 7 && p[1] == 8);
    CHECK(DestroyWindow(own));
    ExitProcess(failed);
}
