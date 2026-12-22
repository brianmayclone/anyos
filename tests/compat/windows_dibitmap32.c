// SPDX-License-Identifier: MIT
// PE32 CBM_INIT converts DWORD-padded source rows into a device bitmap.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API H CreateDIBitmap(H, const H *, H, const void *, const H *, H);
API H GetPixel(H, int, int);
API H SelectObject(H, H);
API int DeleteObject(H);
API int DeleteDC(H);

enum { RED = 0xff, GREEN = 0xff00, BLUE = 0xff0000, WHITE = 0xffffff };
static void check(H dc, H *info, const void *bits, H code) {
    for (H top = 0; top <= 1; ++top, code += 5) {
        info[2] = top ? (H)-2 : 2;
        H image = CreateDIBitmap(dc, info, 4, bits, info, 0);
        if (!image) ExitProcess(code);
        H old = SelectObject(dc, image);
        if (!old) ExitProcess(code + 1);
        int y = top ? 0 : 1;
        if (GetPixel(dc, 0, y) != RED || GetPixel(dc, 1, y) != GREEN)
            ExitProcess(code + 2);
        if (GetPixel(dc, 0, 1-y) != BLUE || GetPixel(dc, 1, 1-y) != WHITE)
            ExitProcess(code + 3);
        if (SelectObject(dc, old) != image || !DeleteObject(image)) ExitProcess(code + 4);
    }
}

void mainCRTStartup(void) {
    H dc = CreateCompatibleDC(0);
    if (!dc) ExitProcess(1);
    // Colors in the palette are RGBQUADs, while GetPixel returns COLORREF.
    static H palette[] = {40, 2, 2, 0x080001, 0, 8, 0, 0, 4, 0,
                          0xff0000, 0x00ff00, 0x0000ff, 0xffffff};
    static const uint8_t indices[] = {0, 1, 99, 99, 2, 3, 99, 99};
    static H rgb[] = {40, 2, 2, 0x180001, 0, 16, 0, 0, 0, 0};
    static const uint8_t pixels[] = {0, 0, 255, 0, 255, 0, 99, 99,
                                     255, 0, 0, 255, 255, 255, 99, 99};
    if (CreateDIBitmap(dc, 0, 4, pixels, rgb, 0)) ExitProcess(2);
    if (CreateDIBitmap(dc, rgb, 4, 0, rgb, 0)) ExitProcess(3);
    if (CreateDIBitmap(dc, rgb, 4, pixels, 0, 0)) ExitProcess(4);
    H empty = CreateDIBitmap(dc, rgb, 0, 0, 0, 0);
    if (!empty || !DeleteObject(empty)) ExitProcess(5);
    check(dc, palette, indices, 10);
    check(dc, rgb, pixels, 20);
    if (!DeleteDC(dc)) ExitProcess(30);
    ExitProcess(0);
}
