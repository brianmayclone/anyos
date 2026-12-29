// SPDX-License-Identifier: MIT
// MinGW, either width: -Os -static -lgdiplus -lgdi32 -luser32
// Compare three 320 x 60 rows at (100,100) in a desktop screenshot.
#include <windows.h>

typedef struct { float x, y, w, h; } Area;
typedef struct { UINT version; void *debug; BOOL thread, codecs; } Startup;
int WINAPI GdiplusStartup(ULONG_PTR *, const Startup *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateFromHDC(HDC, void **);
int WINAPI GdipCreateFromHWND(HWND, void **);
int WINAPI GdipDeleteGraphics(void *);
int WINAPI GdipGetGenericFontFamilySansSerif(void **);
int WINAPI GdipDeleteFontFamily(void *);
int WINAPI GdipCreateFont(void *, float, int, int, void **);
int WINAPI GdipDeleteFont(void *);
int WINAPI GdipCreateSolidFill(UINT, void **);
int WINAPI GdipDeleteBrush(void *);
int WINAPI GdipDrawString(void *, const WCHAR *, int, void *, const Area *, void *, void *);

#define CHECK(expr) do { if (!(expr)) ExitProcess(__LINE__); } while (0)
enum { WIDTH = 320, ROW = 60 };

static void pump(int count) {
    for (int i = 0; i < count; ++i) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(20);
    }
}

int main(void) {
    ULONG_PTR token;
    Startup input = {.version = 1};
    CHECK(!GdiplusStartup(&token, &input, NULL));
    WNDCLASSW wc = {.hInstance = GetModuleHandleW(NULL), .lpfnWndProc = DefWindowProcW,
                    .lpszClassName = L"TextRows", .hbrBackground = GetStockObject(BLACK_BRUSH)};
    CHECK(RegisterClassW(&wc));
    HWND host = CreateWindowW(wc.lpszClassName, L"Text", WS_POPUP | WS_VISIBLE,
                              100, 100, WIDTH, 3 * ROW, NULL, NULL, wc.hInstance, NULL);
    CHECK(host);
    pump(20);
    void *family, *font, *brush;
    CHECK(!GdipGetGenericFontFamilySansSerif(&family));
    CHECK(!GdipCreateFont(family, 24, 0, 2, &font));
    CHECK(!GdipCreateSolidFill(0xffff0000, &brush));
    HDC dc = GetDC(host), mem = CreateCompatibleDC(dc);
    CHECK(dc && mem);
    BITMAPINFO info = {.bmiHeader = {.biSize = sizeof(BITMAPINFOHEADER), .biWidth = WIDTH,
        .biHeight = -ROW, .biPlanes = 1, .biBitCount = 32}};
    void *bits;
    HBITMAP image = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    CHECK(image && bits);
    HGDIOBJ old = SelectObject(mem, image);
    CHECK(old);
    ZeroMemory(bits, WIDTH * ROW * 4);
    for (int i = 0; i < 3; ++i) {
        void *g;
        Area area = {12, 8 + ROW * i, WIDTH - 24, ROW - 16};
        if (i == 2) CHECK(!GdipCreateFromHWND(host, &g));
        else CHECK(!GdipCreateFromHDC(i ? dc : mem, &g));
        CHECK(!GdipDrawString(g, L"Play again  jgyp", -1, font, &area, NULL, brush));
        CHECK(!GdipDeleteGraphics(g));
        CHECK(GdiFlush());
        if (!i) CHECK(BitBlt(dc, 0, 0, WIDTH, ROW, mem, 0, 0, SRCCOPY));
    }
    CHECK(ReleaseDC(host, dc));
    OutputDebugStringA("GdipRows ready\n");
    pump(160);
    CHECK(SelectObject(mem, old));
    CHECK(DeleteObject(image) && DeleteDC(mem));
    CHECK(!GdipDeleteBrush(brush) && !GdipDeleteFont(font) && !GdipDeleteFontFamily(family));
    CHECK(DestroyWindow(host));
    GdiplusShutdown(token);
    return 0;
}
