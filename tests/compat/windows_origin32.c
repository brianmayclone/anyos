// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API int DeleteDC(H);
API int DeleteObject(H);
API int SaveDC(H);
API int RestoreDC(H, int);
API H CreateCompatibleBitmap(H, int, int);
API H SelectObject(H, H);
API H GetPixel(H, int, int);
API int PatBlt(H, int, int, int, int, H);
API int SetMapMode(H, int);
API int SetWindowOrgEx(H, int, int, int *);
API int GetWindowOrgEx(H, int *);
API int SetViewportOrgEx(H, int, int, int *);

void mainCRTStartup(void) {
    H dc = CreateCompatibleDC(0);
    H bitmap = CreateCompatibleBitmap(dc, 10, 10);
    H old = SelectObject(dc, bitmap);
    int org[2];
    if (!dc || !bitmap || !old || SetMapMode(dc, 1) != 1) ExitProcess(1);
    if (!PatBlt(dc, 0, 0, 10, 10, 0x42) || !SaveDC(dc)) ExitProcess(2);
    if (!SetWindowOrgEx(dc, 4, -2, org) || org[0] || org[1]) ExitProcess(3);
    if (!SetViewportOrgEx(dc, 2, 3, 0) || !PatBlt(dc, 5, 1, 1, 1, 0xff0062)) ExitProcess(4);
    if (GetPixel(dc, 5, 1) != 0xffffff || !RestoreDC(dc, -1)) ExitProcess(5);
    if (!GetWindowOrgEx(dc, org) || org[0] || org[1]) ExitProcess(6);
    if (GetPixel(dc, 3, 6) != 0xffffff || GetPixel(dc, 5, 1)) ExitProcess(7);
    if (!SelectObject(dc, old) || !DeleteObject(bitmap) || !DeleteDC(dc)) ExitProcess(8);
    ExitProcess(0);
}
