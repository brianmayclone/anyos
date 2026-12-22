// SPDX-License-Identifier: MIT
// PE32 GDI. Verify pixels and selection lifetimes before opening any window.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateThread(void *, H, H (__stdcall *)(void *), void *, H, H *);
API H WaitForSingleObject(H, H);
API int GetExitCodeThread(H, H *);
API int CloseHandle(H);
API H CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int);
API int DeleteDC(H);
API H SelectObject(H, H);
API H GetCurrentObject(H, unsigned);
API int DeleteObject(H);
API int BitBlt(H, int, int, int, int, H, int, int, H);
API H GetPixel(H, int, int);
API H CreateSolidBrush(H);
API int FillRect(H, const int *, H);
API H GetDC(H);
API int ReleaseDC(H, H);

enum { COPY = 0xcc0020, RED = 0xff, GREEN = 0xff00, BLUE = 0xff0000 };
static H __stdcall abandon_dcs(void *arg) {
    H dc = CreateCompatibleDC(0);
    if (!dc || !SelectObject(dc, *(H *)arg)) return 1;
    // Two passes would exhaust the PE32 table if the slots leaked.
    for (unsigned i = 1; i < 16; ++i)
        if (!CreateCompatibleDC(0)) return 2;
    return 0;
}

void mainCRTStartup(void) {
    H a = CreateCompatibleDC(0), b = CreateCompatibleDC(a);
    if (!a || !b || a == b || CreateCompatibleDC(1234)) ExitProcess(10);
    H first = CreateCompatibleBitmap(a, 6, 4), second = CreateCompatibleBitmap(b, 5, 3);
    if (!first || !second || CreateCompatibleBitmap(a, 8193, 1)) ExitProcess(11);
    H old = SelectObject(a, first);
    if (!old || GetCurrentObject(a, 7) != first || DeleteObject(first) ||
        SelectObject(b, first) || !SelectObject(b, second)) ExitProcess(12);
    H red = CreateSolidBrush(RED), green = CreateSolidBrush(GREEN), blue = CreateSolidBrush(BLUE);
    const int full[] = {0, 0, 6, 4}, stripe[] = {1, 0, 2, 4};
    if (!red || !green || !blue || !FillRect(a, full, red) || !FillRect(a, stripe, green) ||
        !FillRect(b, full, blue)) ExitProcess(13);
    if (!BitBlt(b, -1, 1, 4, 4, a, 0, 0, COPY) || GetPixel(b, 0, 0) != BLUE ||
        GetPixel(b, 0, 1) != GREEN || GetPixel(b, 1, 2) != RED || GetPixel(b, 3, 1) != BLUE)
        ExitProcess(14);
    if (!BitBlt(a, 1, 0, 5, 4, a, 0, 0, COPY) || GetPixel(a, 2, 1) != GREEN ||
        GetPixel(a, 1, 1) != RED) ExitProcess(15);
    if (!BitBlt(b, 0, 1, 5, 2, b, 0, 0, COPY) || GetPixel(b, 0, 1) != BLUE ||
        GetPixel(b, 0, 2) != GREEN) ExitProcess(16);
    if (BitBlt(b, 0, 0, 1, 1, 1234, 0, 0, COPY) || GetPixel(b, 5, 0) != UINT32_MAX ||
        ReleaseDC(0, b)) ExitProcess(17);
    H display = GetDC(0);
    if (!display || DeleteDC(display) || SelectObject(display, first) ||
        !ReleaseDC(0, display)) ExitProcess(18);
    for (unsigned pass = 0; pass < 2; ++pass) {
        H bitmap = CreateCompatibleBitmap(a, 2, 2), status = UINT32_MAX;
        if (!bitmap) ExitProcess(21);
        H worker = CreateThread(0, 0, abandon_dcs, &bitmap, 0, 0);
        if (!worker || WaitForSingleObject(worker, 10000)) ExitProcess(22);
        if (!GetExitCodeThread(worker, &status) || status || !CloseHandle(worker)) ExitProcess(23);
        if (!DeleteObject(bitmap)) ExitProcess(24);
        if (GetCurrentObject(a, 7) != first || DeleteObject(first)) ExitProcess(25);
    }
    if (SelectObject(a, old) != first || !DeleteObject(first) || SelectObject(a, first) ||
        !DeleteDC(a) || DeleteDC(a)) ExitProcess(19);
    if (!DeleteDC(b) || !DeleteObject(second) || !DeleteObject(red) ||
        !DeleteObject(green) || !DeleteObject(blue)) ExitProcess(20);
    ExitProcess(0);
}
