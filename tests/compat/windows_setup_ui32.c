// SPDX-License-Identifier: MIT
// The drawing and window calls behind the pages of setup programs: pictures
// from files, translucent blits, image strips and the update region.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CreateFileW(const W *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int CloseHandle(U);
API int DeleteFileW(const W *);
API int GdiplusStartup(U *, const U *, U *);
API int GdipCreateBitmapFromFile(const W *, U *);
API int GdipCreateHBITMAPFromBitmap(U, U *, U);
API int GdipDisposeImage(U);
API U CreateCompatibleDC(U);
API U CreateDIBSection(U, const void *, U, void **, U, U);
API U CreateBitmap(int, int, U, U, const void *);
API U SelectObject(U, U);
API int GetPixel(U, int, int);
API int GdiFlush(void);
API int AlphaBlend(U, int, int, int, int, U, int, int, int, int, U);
API U ImageList_Create(int, int, U, int, int);
API int ImageList_Add(U, U, U);
API int ImageList_GetImageCount(U);
API W RegisterClassW(const U *);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API U DefWindowProcW(U, U, U, U);
API int ValidateRect(U, const int *);
API int InvalidateRect(U, const int *, int);
API int GetUpdateRect(U, int *, int);
API int WaitMessage(void);
API int PostMessageW(U, U, U, U);
API int PeekMessageW(U *, U, U, U, U);
API int DestroyWindow(U);

void mainCRTStartup(void) {
    // A bitmap file of two pixels, red and blue, stored as 24-bit rows.
    static const uint8_t file[62] = {'B', 'M', 62, [10] = 54, [14] = 40, [18] = 2, [22] = 1, [26] = 1, [28] = 24,
                                     [34] = 8, [54] = 0, 0, 255, 255, 0, 0};
    static const W path[] = L"C:\\setup-ui32.bmp";
    U f = CreateFileW(path, 0x40000000, 0, 0, 2, 0x80, 0), n;
    if (f == UINT32_MAX || !WriteFile(f, file, sizeof file, &n, 0) || !CloseHandle(f)) ExitProcess(1);
    U token, start[4] = {1}, image, strip, dc = CreateCompatibleDC(0), out = CreateCompatibleDC(0);
    if (GdiplusStartup(&token, start, 0)) ExitProcess(2);
    if (GdipCreateBitmapFromFile(L"C:\\no-such-file.bmp", &image) != 10) ExitProcess(3);
    if (GdipCreateBitmapFromFile(path, &image)) ExitProcess(4);
    if (GdipCreateHBITMAPFromBitmap(image, &strip, 0) || GdipDisposeImage(image) || !DeleteFileW(path)) ExitProcess(5);
    if (!SelectObject(dc, strip) || GetPixel(dc, 0, 0) != 0xff || GetPixel(dc, 1, 0) != 0xff0000) ExitProcess(6);

    U header[10] = {40, 4, (U)-2, 0x200001}, *bits;
    U target = CreateDIBSection(0, header, 0, (void **)&bits, 0, 0);
    if (!target || !SelectObject(out, target)) ExitProcess(7);
    // Half red over black, then stretched blue at full strength.
    if (!AlphaBlend(out, 0, 0, 1, 1, dc, 0, 0, 1, 1, 128 << 16) || GetPixel(out, 0, 0) != 128) ExitProcess(8);
    if (!AlphaBlend(out, 2, 0, 2, 2, dc, 1, 0, 1, 1, 255 << 16) || !GdiFlush() || bits[7] << 8 != 0xff00 ||
        bits[1] << 8) ExitProcess(9);
    if (AlphaBlend(out, 0, 0, 1, 1, dc, 2, 0, 1, 1, 255 << 16)) ExitProcess(10); // outside the source

    U list = ImageList_Create(1, 1, 0x20, 2, 0);
    W hidden[] = {0x4000}; // monochrome, second pixel transparent
    U mask = CreateBitmap(2, 1, 1, 1, hidden);
    if (ImageList_Add(list, strip, 0) != 0 || ImageList_Add(list, strip, mask) != 2 ||
        ImageList_GetImageCount(list) != 4) ExitProcess(11);

    U wc[10] = {[1] = (U)DefWindowProcW, [9] = (U)L"SetupUi"}, msg[7];
    U top = RegisterClassW(wc) ? CreateWindowExW(0, L"SetupUi", L"Setup", 0x10000000, 30, 30, 320, 180, 0, 0, 0, 0) : 0;
    if (!top || !ValidateRect(top, 0)) ExitProcess(12);
    int box[4];
    if (GetUpdateRect(top, box, 0) || box[2]) ExitProcess(13);
    int a[4] = {10, 10, 20, 20}, b[4] = {50, 40, 60, 70};
    InvalidateRect(top, a, 0);
    InvalidateRect(top, b, 0);
    if (!GetUpdateRect(top, box, 0) || box[0] != 10 || box[1] != 10 || box[2] != 60 || box[3] != 70) ExitProcess(14);
    while (PeekMessageW(msg, 0, 0, 0, 1)) if (msg[1] == 15) ValidateRect(top, 0);
    if (!PostMessageW(top, 0x8001, 7, 0) || !WaitMessage() || !PeekMessageW(msg, 0, 0x8001, 0x8001, 1) || msg[2] != 7)
        ExitProcess(15);
    ExitProcess(DestroyWindow(top) ? 0 : 16);
}
