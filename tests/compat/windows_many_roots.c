// SPDX-License-Identifier: MIT
// One thread may have many top-level and message-only windows, and every one
// gets its messages. Steam's user interface has more than thirty of the first.
// Exits with 0, or the number of the failed step.
#include <windows.h>
enum { ROOTS = 48, HELPERS = 100, ALL = ROOTS + HELPERS };
static HWND windows[ALL];
static int seen[ALL];

static LRESULT CALLBACK procedure(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP && w < ALL && windows[w] == h) ++seen[w];
    return DefWindowProcA(h, m, w, l);
}
int main(void) {
    WNDCLASSA type = {.lpfnWndProc = procedure, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "ManyRoots"};
    if (!RegisterClassA(&type)) return 1;
    for (int i = 0; i < ALL; ++i) {
        windows[i] = CreateWindowExA(0, "ManyRoots", "Root", WS_POPUP, 10, 10, 64, 32,
                                     i < ROOTS ? NULL : HWND_MESSAGE, NULL, type.hInstance, NULL);
        if (!windows[i]) return i < ROOTS ? 2 : 3;
    }
    ShowWindow(windows[ROOTS - 1], SW_SHOWNOACTIVATE);
    if (!IsWindowVisible(windows[ROOTS - 1])) return 4;
    for (int i = 0; i < ALL; ++i)
        if (!PostMessageA(windows[i], WM_APP, i, 0)) return 5;
    MSG message;
    for (int turn = 0; turn < 100; ++turn) {
        while (PeekMessageA(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&message);
        Sleep(2);
    }
    for (int i = 0; i < ALL; ++i)
        if (seen[i] != 1) return 6;
    for (int i = 0; i < ALL; ++i)
        if (!DestroyWindow(windows[i]) || IsWindow(windows[i])) return 7;
    return 0;
}
