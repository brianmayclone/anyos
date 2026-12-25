// SPDX-License-Identifier: MIT
// DialogBox with an owner: the owner is locked but keeps working, a dialog can
// open another one, and everything is as before when they end.
// Build for both widths: x86_64-w64-mingw32-gcc / i686-w64-mingw32-gcc -O2 FILE -lgdi32
// Exits with 0, or the number of the failed step.
#include <windows.h>

static HWND owner, outer;
static int ticks, failed, inner_result;
static void check(int ok, int step) {
    if (!ok && !failed) failed = step;
}
static const struct {
    DLGTEMPLATE t;
    WORD menu, cls, title;
} box = {{WS_POPUP | WS_CAPTION | WS_SYSMENU, 0, 0, 10, 10, 120, 60}, 0, 0, 0};

static LRESULT CALLBACK window(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_TIMER) {
        ++ticks;
        return 0;
    }
    return DefWindowProcA(h, m, w, l);
}
static INT_PTR CALLBACK inner(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_INITDIALOG) {
        check(l == 34, 10);
        check(!IsWindowEnabled(outer), 11);
        check(!IsWindowEnabled(owner), 12);
        SetTimer(h, 1, 50, NULL);
        return TRUE;
    }
    if (m == WM_TIMER) {
        KillTimer(h, 1);
        check(EndDialog(h, 5), 13);
        return TRUE;
    }
    (void)w;
    return FALSE;
}
static INT_PTR CALLBACK first(HWND h, UINT m, WPARAM w, LPARAM l) {
    static int turns;
    if (m == WM_INITDIALOG) {
        outer = h;
        check(l == 12, 20);
        check(!IsWindowEnabled(owner), 21);
        check(GetParent(h) == owner, 22);
        SetTimer(h, 1, 50, NULL);
        return TRUE;
    }
    if (m == WM_TIMER && ++turns == 5) {
        check(ticks > 0, 23); // the owner got its own timer meanwhile
        check(IsWindowVisible(h), 24);
        inner_result = (int)DialogBoxIndirectParamA(GetModuleHandleA(NULL), &box.t, h, inner, 34);
        check(IsWindowEnabled(h), 25);
        check(!IsWindowEnabled(owner), 26);
        KillTimer(h, 1);
        check(EndDialog(h, 7), 27);
    }
    (void)w;
    return FALSE;
}
int main(void) {
    HINSTANCE self = GetModuleHandleA(NULL);
    WNDCLASSA cls = {.lpfnWndProc = window, .hInstance = self, .lpszClassName = "DialogOwner"};
    RegisterClassA(&cls);
    owner = CreateWindowA("DialogOwner", "Owner", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, 0, 0, self, 0);
    if (!owner) return 1;
    SetTimer(owner, 1, 20, NULL);
    int result = (int)DialogBoxIndirectParamA(self, &box.t, owner, first, 12);
    if (failed) return failed;
    if (result != 7) return 2;
    if (inner_result != 5) return 3;
    if (!IsWindowEnabled(owner) || IsWindow(outer)) return 4;
    if (DialogBoxIndirectParamA(self, &box.t, (HWND)0x3ffffff0, first, 12) > 0) return 5;
    // The desktop as the owner means none. The other windows of the thread stay.
    HWND other = owner;
    owner = GetDesktopWindow();
    int alone = (int)DialogBoxIndirectParamA(self, &box.t, owner, inner, 34);
    int before = ticks;
    MSG message;
    for (int i = 0; i < 100 && ticks < before + 3; ++i) {
        while (PeekMessageA(&message, NULL, 0, 0, PM_REMOVE)) {
            if (message.message == WM_QUIT) return 7;
            DispatchMessageA(&message);
        }
        Sleep(10);
    }
    RECT place;
    if (!IsWindow(other) || !IsWindowVisible(other) || ticks < before + 3) return 8;
    if (!GetWindowRect(other, &place) || place.right - place.left < 100 || !SetWindowTextA(other, "Still here")) return 9;
    DestroyWindow(other);
    return alone == 5 ? (failed == 11 || failed == 12 || !failed ? 0 : failed) : 6;
}
