// SPDX-License-Identifier: MIT
// Which of two child windows in the same place is seen? With WS_CLIPSIBLINGS
// the one created first, without it the one created last. HWND_BOTTOM puts a
// window behind the others. A group box never hides what it frames.
// In each of the six places the red window has to be
// in front of a blue one. The whole window starts with opacity 0, as programs do
// that fade in, and is seen once it is no longer layered.
// windows_sibling_order.py checks the picture. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
enum { SIDE = 100, PLACES = 6 };
static HWND frame;
static LRESULT CALLBACK pane(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m != WM_PAINT) return DefWindowProcW(h, m, w, l);
    PAINTSTRUCT p;
    RECT r;
    HBRUSH brush = CreateSolidBrush(GetWindowLongW(h, GWL_ID) == 1 ? RGB(255, 0, 0) : RGB(0, 0, 255));
    HDC dc = BeginPaint(h, &p);
    GetClientRect(h, &r);
    FillRect(dc, &r, brush);
    EndPaint(h, &p);
    DeleteObject(brush);
    return 0;
}
static HWND child(int place, int id, DWORD clip) {
    HWND h = CreateWindowExW(0, L"SiblingPane", NULL, WS_CHILD | WS_VISIBLE | clip, place * SIDE, 0, SIDE, SIDE,
                             frame, (HMENU)(INT_PTR)id, GetModuleHandleW(NULL), NULL);
    if (!h) ExitProcess(2);
    return h;
}
void start(void) {
    WNDCLASSW c;
    unsigned char *byte = (unsigned char *)&c;
    for (unsigned i = 0; i < sizeof c; ++i) ((volatile unsigned char *)byte)[i] = 0;
    c.lpfnWndProc = pane;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"SiblingPane";
    if (!RegisterClassW(&c)) ExitProcess(1);
    c.lpfnWndProc = DefWindowProcW;
    c.lpszClassName = L"SiblingFrame";
    if (!RegisterClassW(&c)) ExitProcess(1);
    frame = CreateWindowExW(WS_EX_LAYERED, L"SiblingFrame", L"Siblings", WS_POPUP, 100, 100, PLACES * SIDE, SIDE, NULL, NULL, c.hInstance, NULL);
    if (!frame) ExitProcess(2);
    child(0, 1, WS_CLIPSIBLINGS), child(0, 2, WS_CLIPSIBLINGS);
    child(1, 2, 0), child(1, 1, 0);
    HWND first = child(2, 2, WS_CLIPSIBLINGS);
    child(2, 1, WS_CLIPSIBLINGS);
    if (!SetWindowPos(first, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)) ExitProcess(3);
    // A list drawn by the desktop behind a window drawn by the program
    child(3, 1, WS_CLIPSIBLINGS);
    if (!CreateWindowExW(0, L"LISTBOX", NULL, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 3 * SIDE, 0, SIDE, SIDE, frame, NULL, c.hInstance, NULL))
        ExitProcess(2);
    // A clipped child is created behind its siblings. Explicit HWND_TOP must
    // change both the visible order and the order returned by GetWindow.
    HWND blue = child(4, 2, WS_CLIPSIBLINGS), red = child(4, 1, WS_CLIPSIBLINGS);
    UINT keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if (!SetWindowPos(red, HWND_TOP, 0, 0, 0, 0, keep) || GetWindow(blue, GW_HWNDFIRST) != red) ExitProcess(5);
    if (!SetWindowPos(blue, HWND_TOP, 0, 0, 0, 0, keep | SWP_NOZORDER) || GetWindow(red, GW_HWNDFIRST) != red)
        ExitProcess(6);
    // As the installer pages of NSIS create them: first the frame, then its contents
    if (!CreateWindowExW(WS_EX_TRANSPARENT, L"BUTTON", L"Group", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | BS_GROUPBOX, 5 * SIDE, 0,
                         SIDE, SIDE, frame, NULL, c.hInstance, NULL))
        ExitProcess(2);
    child(5, 1, WS_CLIPSIBLINGS);
    if (!SetLayeredWindowAttributes(frame, 0, 0, LWA_ALPHA)) ExitProcess(4);
    ShowWindow(frame, SW_SHOWNORMAL);
    UpdateWindow(frame);
    SetWindowLongW(frame, GWL_EXSTYLE, 0);
    SetTimer(frame, 1, 60000, NULL);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0 && m.message != WM_TIMER && m.message != WM_KEYDOWN) DispatchMessageW(&m);
    ExitProcess(0);
}
