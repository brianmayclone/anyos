// SPDX-License-Identifier: MIT
// A full screen window follows a change of the display mode, PE32 and PE32+.
// Games size their pictures by the WM_SIZE that MoveWindow sends, also when a
// thread for drawing changes the mode. The exit code names the failed line.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>

static int sizes, last_w, last_h, changes, places;
static HWND window;
static DEVMODEW wanted;
#define CHECK(x) do { if (!(x)) { \
    RECT r = {0}; GetClientRect(window, &r); \
    printf("line %d: %d sizes, last %dx%d, client %ldx%ld, %d places, %d changes, want %lux%lu\n", __LINE__, sizes, last_w, last_h, \
           r.right, r.bottom, places, changes, wanted.dmPelsWidth, wanted.dmPelsHeight); \
    fflush(stdout); ChangeDisplaySettingsExW(NULL, NULL, NULL, 0, NULL); ExitProcess(__LINE__); } } while (0)

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_SIZE) ++sizes, last_w = LOWORD(l), last_h = HIWORD(l);
    if (m == WM_WINDOWPOSCHANGED) ++places;
    if (m == WM_DISPLAYCHANGE) ++changes;
    return DefWindowProcW(h, m, w, l);
}
static void pump(DWORD ms) {
    MSG m;
    for (DWORD t = GetTickCount(); GetTickCount() - t < ms; Sleep(5))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
static RECT screen(void) {
    MONITORINFO i = {.cbSize = sizeof i};
    GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY), &i);
    return i.rcMonitor;
}
static DWORD WINAPI change(void *p) {
    (void)p;
    if (ChangeDisplaySettingsExW(NULL, &wanted, NULL, CDS_FULLSCREEN, NULL)) return 1;
    RECT r = screen();
    if (r.right != (LONG)wanted.dmPelsWidth || r.bottom != (LONG)wanted.dmPelsHeight) return 2;
    if (!MoveWindow(window, r.left, r.top, r.right - r.left, r.bottom - r.top, TRUE)) return 3;
    GetClientRect(window, &r);
    return r.right == (LONG)wanted.dmPelsWidth && r.bottom == (LONG)wanted.dmPelsHeight ? 0 : 4;
}
static int follows(void) { return sizes && last_w == (int)wanted.dmPelsWidth && last_h == (int)wanted.dmPelsHeight; }

int main(void) {
    DEVMODEW now = {.dmSize = sizeof now}, mode = {.dmSize = sizeof mode};
    CHECK(EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &now));
    DEVMODEW other[2] = {{.dmSize = 0}};
    int found = 0;
    for (DWORD i = 0; found < 2 && EnumDisplaySettingsW(NULL, i, &mode); ++i) {
        if (mode.dmPelsWidth < 640 || mode.dmBitsPerPel != 32 || (mode.dmPelsWidth == now.dmPelsWidth && mode.dmPelsHeight == now.dmPelsHeight)) continue;
        if (found && other[0].dmPelsWidth == mode.dmPelsWidth && other[0].dmPelsHeight == mode.dmPelsHeight) continue;
        other[found++] = mode;
    }
    CHECK(found == 2);
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"ModeSwitch"};
    CHECK(RegisterClassW(&c));
    window = CreateWindowExW(WS_EX_TOPMOST, c.lpszClassName, L"Mode", WS_POPUP | WS_VISIBLE, 0, 0, now.dmPelsWidth, now.dmPelsHeight, NULL, NULL, c.hInstance, NULL);
    CHECK(window);
    pump(500);
    // In the thread of the window: the size arrives before MoveWindow returns.
    wanted = other[0], sizes = 0;
    DWORD r = change(NULL);
    printf("same thread %lu\n", r);
    CHECK(!r && follows());
    pump(500);
    CHECK(follows() && changes);
    // From another thread, as Direct3D does it for a game.
    wanted = other[1], sizes = 0, changes = 0;
    HANDLE t = CreateThread(NULL, 0, change, NULL, 0, NULL);
    CHECK(t);
    pump(700);
    CHECK(!WaitForSingleObject(t, 3000) && GetExitCodeThread(t, &r));
    printf("other thread %lu\n", r);
    CHECK(!r && follows());
    // Back again, and the same size once more sends nothing.
    wanted = now, sizes = 0;
    CHECK(!change(NULL) && follows());
    pump(300);
    sizes = 0;
    CHECK(MoveWindow(window, 0, 0, now.dmPelsWidth, now.dmPelsHeight, TRUE) && !sizes);
    CHECK(!ChangeDisplaySettingsExW(NULL, NULL, NULL, 0, NULL));
    DestroyWindow(window);
    return 0;
}
