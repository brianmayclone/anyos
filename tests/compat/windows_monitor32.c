// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef struct { int x, y; } Point;
#define API __declspec(dllimport) __stdcall
API U GetDesktopWindow(void);
API int GetWindowRect(U, int *);
API int GetClientRect(U, int *);
API int IsWindowVisible(U);
API U MonitorFromWindow(U, U);
API U MonitorFromPoint(Point, U);
API U MonitorFromRect(const int *, U);
API int GetMonitorInfoW(U, void *);
API int GetMonitorInfoA(U, void *);
API int GetSystemMetrics(int);
API int SystemParametersInfoW(U, U, void *, U);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    U m = MonitorFromWindow(0, 1), work[4], info[27];
    int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
    if (!m || w <= 0 || h <= 0 || MonitorFromWindow(0, 0) ||
        MonitorFromPoint((Point){w, h - 1}, 0) ||
        MonitorFromPoint((Point){-1, 0}, 2) != m ||
        MonitorFromPoint((Point){w - 1, h - 1}, 0) != m)
        ExitProcess(1);
    int outside[4] = {w, 0, w + 1, 1};
    if (MonitorFromRect(outside, 0) || MonitorFromRect(outside, 1) != m ||
        MonitorFromRect(outside, 2) != m)
        ExitProcess(11);
    outside[0]--;
    if (MonitorFromRect(outside, 0) != m) ExitProcess(12);
    U desktop = GetDesktopWindow();
    int rect[4];
    if (!desktop || GetDesktopWindow() != desktop || !IsWindowVisible(desktop) ||
        IsWindowVisible(0) || MonitorFromWindow(desktop, 0) != m ||
        !GetWindowRect(desktop, rect) || rect[0] || rect[1] || rect[2] != w || rect[3] != h)
        ExitProcess(9);
    rect[3] = -1;
    if (!GetClientRect(desktop, rect) || rect[0] || rect[1] || rect[2] != w || rect[3] != h)
        ExitProcess(10);
    info[0] = 39;
    info[1] = 1234;
    if (GetMonitorInfoW(m, info) || info[1] != 1234)
        ExitProcess(2);
    info[0] = 40;
    if (GetMonitorInfoW(0, info) || !GetMonitorInfoW(m, info) || info[1] || info[2] ||
        info[3] != (U)w || info[4] != (U)h || info[9] != 1 ||
        !SystemParametersInfoW(0x30, 0, work, 0))
        ExitProcess(3);
    for (U i = 0; i < 4; ++i)
        if (info[5 + i] != work[i]) ExitProcess(4);
    info[0] = 104;
    info[26] = 1234;
    if (!GetMonitorInfoW(m, info) || info[26] != 1234) ExitProcess(5);
    for (U i = 0; i < sizeof("\\\\.\\DISPLAY1"); ++i)
        if (((uint16_t *)(info + 10))[i] != L"\\\\.\\DISPLAY1"[i]) ExitProcess(6);
    info[0] = 72;
    info[18] = 1234;
    if (!GetMonitorInfoA(m, info) || info[18] != 1234) ExitProcess(7);
    for (U i = 0; i < sizeof("\\\\.\\DISPLAY1"); ++i)
        if (((char *)(info + 10))[i] != "\\\\.\\DISPLAY1"[i]) ExitProcess(8);
    ExitProcess(0);
}
