// SPDX-License-Identifier: MIT
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleA(const char *);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H DefWindowProcW(H, U, H, H);
API int DestroyWindow(H);
API H GetDC(H);
API int ReleaseDC(H, H);
API int GetDeviceCaps(H, int);
API int InvalidateRect(H, const int *, int);
API int PeekMessageW(void *, H, U, U, U);
API H DispatchMessageW(const void *);
API H BeginPaint(H, void *);
API int EndPaint(H, const void *);
API H CreateSolidBrush(U);
API int DeleteObject(H);
API int FillRect(H, const int *, H);

static H child;
static int paints;
static H __stdcall proc(H hwnd, U message, H w, H l) {
    if (hwnd == child && message == 15) {
        H ps[9];
        H dc = BeginPaint(hwnd, ps);
        H red = CreateSolidBrush(255);
        int rect[4] = {0, 0, 200, 80};
        if (!dc || !red || !FillRect(dc, rect, red) || !DeleteObject(red) || !EndPaint(hwnd, ps))
            ExitProcess(6);
        ++paints;
        return 0;
    }
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"PaintTest", 0};
    U atom = RegisterClassExW(wc);
    H root = CreateWindowExW(0, atom, L"Paint", 0x90000000, 0, 0, 320, 100, 0, 0, module, 0);
    if (!atom || !root)
        ExitProcess(1);
    child = CreateWindowExW(0, atom, NULL, 0x50000000, 10, 10, 200, 80, root, 99, module, 0);
    if (!child)
        ExitProcess(2);
    H dc = GetDC(child);
    if (!dc || !GetDeviceCaps(dc, 88) || !ReleaseDC(child, dc))
        ExitProcess(3);
    H msg[6];
    for (int i = 1; i <= 2; ++i) {
        if (!InvalidateRect(child, NULL, 0))
            ExitProcess(4);
        int attempts = 0;
        while (!PeekMessageW(msg, child, 15, 15, 1)) {
            if (++attempts == 32)
                ExitProcess(5);
        }
        DispatchMessageW(msg);
        if (paints != i)
            ExitProcess(7);
    }
    DestroyWindow(root);
    ExitProcess(0);
}
