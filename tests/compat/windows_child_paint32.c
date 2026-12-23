// SPDX-License-Identifier: MIT
// PE32 retained canvases. Expect a dark navy window with orange and teal
// panels, each with a white inset stripe. The parent is painted last.
#include <stdint.h>
typedef uint32_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H GetModuleHandleW(const W *);
API void Sleep(H);
API W RegisterClassExW(const H *);
API H DefWindowProcW(H, H, H, H);
API H CreateWindowExW(H, const W *, const W *, H, int, int, int, int, H, H, H, H);
API int DestroyWindow(H);
API H BeginPaint(H, void *);
API int EndPaint(H, const void *);
API H GetDC(H);
API int ReleaseDC(H, H);
API H CreateSolidBrush(H);
API int DeleteObject(H);
API int FillRect(H, const int *, H);
API H GetPixel(H, int, int);
API int GdiFlush(void);
API H SendMessageW(H, H, H, H);
typedef int (__stdcall *Enumerator)(H, intptr_t);
API int EnumWindows(Enumerator, intptr_t);
API H GetLastError(void);

static H windows[3], paints[3];
static const H colors[] = {0x452619, 0x327afa, 0x96a610}; // COLORREF
static void fill(H dc, const int *area, H color, H code) {
    H brush = CreateSolidBrush(color);
    if (!brush || !FillRect(dc, area, brush) || !DeleteObject(brush)) ExitProcess(code);
}

static H __stdcall proc(H hwnd, H msg, H w, H l) {
    if (msg == 0x81) return 1;
    if (msg == 15) {
        for (H i = 0; i < 3; ++i) {
            if (windows[i] != hwnd) continue;
            H ps[16];
            H dc = BeginPaint(hwnd, ps);
            if (!dc || ps[0] != dc) ExitProcess(10 + i);
            // Oversized fills must clip to each local surface.
            static const int full[] = {-4, -4, 600, 360};
            fill(dc, full, colors[i], 20 + i);
            if (GetPixel(dc, 6, 6) != colors[i]) ExitProcess(30 + i);
            if (!EndPaint(hwnd, ps)) ExitProcess(40 + i);
            ++paints[i];
            return 0;
        }
    }
    return DefWindowProcW(hwnd, msg, w, l);
}

// Count the root window and any child that must not be reported.
static H roots, children;
static int __stdcall enumerate(H hwnd, intptr_t data) {
    if (data != 0x1234) ExitProcess(90);
    roots += hwnd == windows[0];
    children += hwnd == windows[1] || hwnd == windows[2];
    return 1;
}
static int __stdcall stop(H hwnd, intptr_t data) {
    (void)hwnd;
    ++*(H *)data;
    return 0;
}

void mainCRTStartup(void) {
    static const W name[] = L"ChildCanvas32";
    H module = GetModuleHandleW(0);
    H wc[12] = {sizeof wc, 0, (H)proc, [5] = module, [10] = (H)name};
    if (!module || !RegisterClassExW(wc)) ExitProcess(1);
    windows[0] = CreateWindowExW(0, name, L"WXE child surfaces", 0x10cf0000,
                                 40, 40, 460, 240, 0, 0, module, 0);
    if (!windows[0]) ExitProcess(2);
    for (H i = 1; i <= 2; ++i) {
        windows[i] = CreateWindowExW(0, name, L"", 0x50000000, i == 1 ? 20 : 232,
                                     20, 192, 144, windows[0], i, module, 0);
        if (!windows[i]) ExitProcess(2 + i);
        SendMessageW(windows[i], 15, 0, 0);
        if (!paints[i]) ExitProcess(5 + i);
    }
    H calls = 0;
    if (!EnumWindows(enumerate, 0x1234) || roots != 1 || children ||
        EnumWindows(stop, (intptr_t)&calls) || calls != 1 ||
        EnumWindows(0, 0) || GetLastError() != 87) ExitProcess(91);
    H dc[3];
    for (H i = 0; i < 3; ++i) {
        dc[i] = GetDC(windows[i]);
        if (!dc[i]) ExitProcess(50 + i);
    }
    static const int stripe[] = {16, 16, 176, 26};
    fill(dc[1], stripe, 0xffffff, 53);
    if (GetPixel(dc[2], 20, 20) != colors[2]) ExitProcess(54);
    fill(dc[2], stripe, 0xffffff, 55);
    if (!GdiFlush()) ExitProcess(56);
    SendMessageW(windows[0], 15, 0, 0);
    if (!paints[0]) ExitProcess(5);
    for (H i = 0; i < 3; ++i) {
        if (GetPixel(dc[i], 6, 6) != colors[i] ||
            GetPixel(dc[i], 20, 20) != (i ? 0xffffff : colors[0])) ExitProcess(60 + i);
        if (i && GetPixel(dc[i], 192, 6) != UINT32_MAX) ExitProcess(63 + i);
        if (!ReleaseDC(windows[i], dc[i])) ExitProcess(70 + i);
    }
    Sleep(3000);
    if (!DestroyWindow(windows[0])) ExitProcess(80);
    ExitProcess(0);
}
