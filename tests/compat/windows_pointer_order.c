// SPDX-License-Identifier: MIT
// Which child window has the pointer where several overlap, as in Notepad++:
// its tab control covers the text. Also what a child leaves to the window around
// it. Exit 0, or a bit for each failure.
// i686-w64-mingw32-gcc -Os -s -static -Wall -Wextra -o po32.exe windows_pointer_order.c -lgdi32 -lcomctl32
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

static int wheels;
static HWND asked; // for the menu of this window
static LPARAM place;
static LRESULT CALLBACK around(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_MOUSEWHEEL) return ++wheels, 0;
    if (m == WM_CONTEXTMENU) return asked = (HWND)w, place = l, 0;
    return DefWindowProcA(h, m, w, l);
}
static HWND frame;
static HWND child(const char *type, DWORD style, int x, int y, int w, int h) {
    return CreateWindowA(type, "x", WS_CHILD | WS_VISIBLE | style, x, y, w, h, frame, NULL, GetModuleHandleA(NULL), NULL);
}
static HWND at(int x, int y) {
    POINT p = {x, y};
    ClientToScreen(frame, &p);
    return WindowFromPoint(p);
}
static int failed(int number, const char *what, int ok) {
    printf("POINTER %d %s: %s\n", number, what, ok ? "ok" : "WRONG");
    return !ok;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    INITCOMMONCONTROLSEX set = {sizeof set, ICC_TAB_CLASSES};
    InitCommonControlsEx(&set);
    WNDCLASSA type = {.lpfnWndProc = around, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "PointerFrame"};
    RegisterClassA(&type);
    type.lpfnWndProc = DefWindowProcA, type.lpszClassName = "PointerPane";
    RegisterClassA(&type);
    frame = CreateWindowA("PointerFrame", "Pointer", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 640, 400, NULL, NULL, type.hInstance, NULL);
    TCITEMA item = {.mask = TCIF_TEXT, .pszText = (char *)"tab"};
    int wrong = 0;

    // The text first, then the tabs over it
    HWND text = child("PointerPane", 0, 0, 40, 200, 100), tabs = child(WC_TABCONTROLA, WS_CLIPSIBLINGS, 0, 0, 200, 140);
    SendMessageA(tabs, TCM_INSERTITEMA, 0, (LPARAM)&item);
    wrong |= failed(1, "text below later tabs", at(100, 100) == text) << 0;
    wrong |= failed(2, "the tab itself", at(10, 8) == tabs) << 1;
    // The tabs first, then a page
    tabs = child(WC_TABCONTROLA, WS_CLIPSIBLINGS, 200, 0, 200, 140);
    SendMessageA(tabs, TCM_INSERTITEMA, 0, (LPARAM)&item);
    HWND page = child("PointerPane", WS_CLIPSIBLINGS, 200, 40, 200, 100);
    wrong |= failed(3, "page over earlier tabs", at(300, 100) == page) << 2;
    // The one created first is in front when both leave out what covers them
    HWND first = child("PointerPane", WS_CLIPSIBLINGS, 0, 150, 100, 100), second = child("PointerPane", WS_CLIPSIBLINGS, 0, 150, 100, 100);
    wrong |= failed(4, "first of two", at(50, 200) == first) << 3;
    SetWindowPos(first, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    wrong |= failed(5, "after HWND_BOTTOM", at(50, 200) == second) << 4;
    BringWindowToTop(first);
    wrong |= failed(6, "after BringWindowToTop", at(50, 200) == first) << 5;
    // A group box and a label let the pointer through
    HWND inside = child("PointerPane", 0, 220, 170, 60, 40);
    child("BUTTON", BS_GROUPBOX, 200, 150, 150, 100);
    child("STATIC", 0, 220, 170, 60, 40);
    wrong |= failed(7, "in a group box", at(250, 190) == inside) << 6;
    // The wheel goes on to the window around
    SendMessageA(text, WM_MOUSEWHEEL, MAKEWPARAM(0, WHEEL_DELTA), 0);
    wrong |= failed(8, "wheel of a child", wheels == 1) << 7;
    // The right button of a child asks the window around for the menu
    POINT p = {5, 6};
    ClientToScreen(text, &p);
    SendMessageA(text, WM_RBUTTONUP, 0, MAKELPARAM(5, 6));
    wrong |= failed(9, "menu of a child", asked == text && place == MAKELPARAM(p.x, p.y)) << 8;
    char name[32] = "";
    GetClassNameA(tabs, name, sizeof name);
    wrong |= failed(10, "class of the tabs", !lstrcmpiA(name, WC_TABCONTROLA)) << 9;
    return wrong;
}
