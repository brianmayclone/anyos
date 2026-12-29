// SPDX-License-Identifier: MIT
// A program keeps its window DC while the window loses its frame and its client
// area grows, as the loading window of Steam does through SDL. The next picture
// has to cover the new client area. Build and run: build-pe-kept-dc.sh, windows_kept_dc.py
#include <windows.h>
#include <stdio.h>
enum { WIDTH = 700, HEIGHT = 440 };
// Like SDL: never calls BeginPaint, which would bring the pixels to the new size.
static LRESULT CALLBACK procedure(HWND window, UINT message, WPARAM w, LPARAM l) {
    if (message == WM_ERASEBKGND) return 1;
    if (message == WM_PAINT) return ValidateRect(window, NULL), 0;
    return DefWindowProcW(window, message, w, l);
}
static void messages(int ms) {
    MSG msg;
    for (DWORD start = GetTickCount(); GetTickCount() - start < (DWORD)ms; Sleep(10))
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
}
int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW type = {.lpfnWndProc = procedure, .lpszClassName = L"KeptDc"};
    if (!RegisterClassW(&type)) return 1;
    HWND window = CreateWindowExW(0, type.lpszClassName, L"Kept DC", WS_OVERLAPPEDWINDOW, 100, 100, WIDTH, HEIGHT, NULL, NULL, NULL, NULL);
    HDC dc = GetDC(window), memory = CreateCompatibleDC(dc);
    BITMAPINFO info = {.bmiHeader = {sizeof(BITMAPINFOHEADER), WIDTH, -HEIGHT, 1, 32, BI_RGB}};
    DWORD *pixels = NULL;
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&pixels, NULL, 0);
    if (!window || !dc || !memory || !bitmap || !SelectObject(memory, bitmap)) return 2;
    for (int i = 0; i < WIDTH * HEIGHT; ++i) pixels[i] = 0xd84028;
    if (!BitBlt(dc, 0, 0, WIDTH, HEIGHT, memory, 0, 0, SRCCOPY)) return 3;
    SetWindowLongPtrW(window, GWL_STYLE, WS_POPUP);
    SetWindowPos(window, NULL, 100, 100, WIDTH, HEIGHT, SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    RECT now;
    GetClientRect(window, &now);
    printf("KEPT client %ldx%ld\n", now.right, now.bottom);
    if (now.right != WIDTH || now.bottom != HEIGHT) return 4;
    messages(300);
    static const DWORD colors[] = {0x20c068, 0x2068c0};
    for (int kind = 0; kind < 2; ++kind) {
        for (int i = 0; i < WIDTH * HEIGHT; ++i) pixels[i] = colors[kind];
        if (kind ? StretchDIBits(dc, 0, 0, WIDTH, HEIGHT, 0, 0, WIDTH, HEIGHT, pixels, &info, DIB_RGB_COLORS, SRCCOPY) != HEIGHT
                 : !BitBlt(dc, 0, 0, WIDTH, HEIGHT, memory, 0, 0, SRCCOPY)) return 5;
        messages(700);
        printf("KEPT_%d\n", kind);
        messages(2500);
    }
    ReleaseDC(window, dc);
    return 0;
}
