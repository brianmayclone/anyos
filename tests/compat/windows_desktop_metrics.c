// SPDX-License-Identifier: MIT
// Build with MinGW x64, -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -luser32 -lgdi32 -lkernel32.
#include <windows.h>

void mainCRTStartup(void) {
    WNDCLASSW cls = {0};
    cls.hInstance = GetModuleHandleW(NULL);
    cls.lpfnWndProc = DefWindowProcW;
    cls.lpszClassName = L"DesktopMetricProbe";
    if (!RegisterClassW(&cls)) ExitProcess(1);
    HWND owner = CreateWindowW(cls.lpszClassName, L"Metric probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                               80, 80, 460, 180, NULL, NULL, cls.hInstance, NULL);
    if (!owner) ExitProcess(2);
    HWND desktop = GetDesktopWindow();
    HDC first = GetWindowDC(desktop), second = GetDC(desktop);
    if (!desktop || !first || !second || first == second ||
        GetDeviceCaps(first, LOGPIXELSY) <= 0 ||
        GetDeviceCaps(first, LOGPIXELSY) != GetDeviceCaps(second, LOGPIXELSX)) ExitProcess(3);
    SIZE a = {0}, w = {0};
    if (!GetTextExtentPointA(first, "Abc", 3, &a) || !GetTextExtentPointW(first, L"Abc", 3, &w) ||
        a.cx <= 0 || a.cy <= 0 || a.cx != w.cx || a.cy != w.cy) ExitProcess(5);
    if (ReleaseDC(owner, first) || !ReleaseDC(desktop, first) || !ReleaseDC(desktop, second))
        ExitProcess(4);
    DestroyWindow(owner);
    ExitProcess(0);
}
