// SPDX-License-Identifier: MIT
// MinGW, either width: -Os -static -lgdiplus -lgdi32 -luser32
// Compare three 320 x 60 rows at (100,100) in a desktop screenshot.
#include <windows.h>
#include <stdio.h>
#include <string.h>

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

int WINAPI GdipCreateBitmapFromScan0(int, int, int, int, BYTE *, void **);
int WINAPI GdipGetImageGraphicsContext(void *, void **);
int WINAPI GdipDisposeImage(void *);

#define CHECK(expr) do { if (!(expr)) ExitProcess(__LINE__); } while (0)
enum { WIDTH = 320, ROW = 60 };

static void pump(int count) {
    for (int i = 0; i < count; ++i) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(20);
    }
}

// Unlike the DIB row, this target is a GDI+ image with no caller-supplied DC.
static int image_row(void *font, void *brush, int reverse, int report) {
    enum { STRIDE = WIDTH + 4 };
    static UINT pixels[ROW][STRIDE], reference[ROW][WIDTH];
    for (int y = 0; y < ROW; ++y)
        for (int x = 0; x < STRIDE; ++x)
            pixels[y][x] = x < WIDTH ? 0xff000000 : 0x12345678;
    void *image, *g;
    int pitch = (reverse ? -1 : 1) * STRIDE * 4;
    BYTE *start = (BYTE *)pixels[reverse ? ROW - 1 : 0];
    CHECK(!GdipCreateBitmapFromScan0(WIDTH, ROW, pitch, 0x26200a, start, &image));
    CHECK(!GdipGetImageGraphicsContext(image, &g));
    Area area = {12, 8, WIDTH - 24, ROW - 16};
    int status = GdipDrawString(g, L"Play again  jgyp", -1, font, &area, NULL, brush);
    CHECK(!GdipDeleteGraphics(g));
    CHECK(!GdipDisposeImage(image));
    unsigned ink = 0, guards = 0, different = 0, changed = 0;
    for (int y = 0; y < ROW; ++y) {
        UINT *line = pixels[reverse ? ROW - 1 - y : y];
        for (int x = 0; x < STRIDE; ++x) {
            if (x >= WIDTH) guards += line[x] != 0x12345678;
            else {
                if (!reverse) reference[y][x] = line[x];
                else different += line[x] != reference[y][x];
                if (line[x] == 0xff000000) continue;
                ++changed;
                guards += y < 8 || y >= ROW - 8 || x < 12 || x >= WIDTH - 12;
                ink += (line[x] >> 16) > 0xff80 && !(line[x] & 0xffff); // opaque red above 128
            }
        }
    }
    int failed = status || ink < 100 || guards || different;
    if (report || failed) {
        char msg[160];
        sprintf(msg, "GdipImage pitch=%d status=%d red=%u guards=%u changed=%u different=%u\n",
                pitch, status, ink, guards, changed, different);
        OutputDebugStringA(msg);
    }
    return failed;
}

int main(int argc, char **argv) {
    int image_only = argc == 2 && !strcmp(argv[1], "image");
    int stress = argc == 2 && !strcmp(argv[1], "stress");
    if (argc != 1 && !image_only && !stress) return 2;
    ULONG_PTR token;
    Startup input = {.version = 1};
    CHECK(!GdiplusStartup(&token, &input, NULL));
    void *family, *font, *brush;
    CHECK(!GdipGetGenericFontFamilySansSerif(&family));
    CHECK(!GdipCreateFont(family, 24, 0, 2, &font));
    CHECK(!GdipCreateSolidFill(0xffff0000, &brush));
    if (image_only || stress) {
        // Exceed the 32 PE32 DC slots even if only one pitch leaks a scratch DC.
        int pairs = stress ? 40 : 1, failed = 0;
        for (int i = 0; i < pairs; ++i) {
            int report = !i || i == pairs - 1;
            failed |= image_row(font, brush, 0, report);
            failed |= image_row(font, brush, 1, report) << 1;
        }
        CHECK(!GdipDeleteBrush(brush) && !GdipDeleteFont(font) && !GdipDeleteFontFamily(family));
        GdiplusShutdown(token);
        if (stress) {
            char msg[64];
            sprintf(msg, "GdipStress pairs=%d failed=%d\n", pairs, failed);
            OutputDebugStringA(msg);
        }
        return failed;
    }
    WNDCLASSW wc = {.hInstance = GetModuleHandleW(NULL), .lpfnWndProc = DefWindowProcW,
                    .lpszClassName = L"TextRows", .hbrBackground = GetStockObject(BLACK_BRUSH)};
    CHECK(RegisterClassW(&wc));
    HWND host = CreateWindowW(wc.lpszClassName, L"Text", WS_POPUP | WS_VISIBLE,
                              100, 100, WIDTH, 3 * ROW, NULL, NULL, wc.hInstance, NULL);
    CHECK(host);
    pump(20);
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
