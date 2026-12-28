// SPDX-License-Identifier: MIT
// PE32+: palettes, regions, mapping and window functions that programs load on
// demand. What WXE lacks has to fail, not to end the program.
// Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
typedef struct { U size, mask, style, max_height; void *background; U help; uintptr_t data; } MenuInfo;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API H CreateCompatibleDC(H);
API int DeleteDC(H);
API H CreateDIBSection(H, const void *, U, void **, H, U);
API H SelectObject(H, H);
API int DeleteObject(H);
API H CreateHalftonePalette(H);
API U GetPaletteEntries(H, U, U, void *);
API H CreateEllipticRgn(int, int, int, int);
API H CreatePolyPolygonRgn(const Point *, const int *, int, int);
API int PtInRegion(H, int, int);
API int GetMetaRgn(H, H);
API int BeginPath(H);
API int EndPath(H);
API int GetPath(H, Point *, uint8_t *, int);
API int SetICMMode(H, int);
API int GetColorAdjustment(H, W *);
API int GetCharWidth32W(H, U, U, int *);
API int GetCharWidthFloatW(H, U, U, float *);
API int SetMapMode(H, int);
API int SetWindowExtEx(H, int, int, Point *);
API int GetWindowExtEx(H, Point *);
API int ScaleWindowExtEx(H, int, int, int, int, Point *);
API int DrawCaption(H, H, const Rect *, U);
API int GrayStringW(H, H, void *, intptr_t, int, int, int, int, int);
API int PrintWindow(H, H, U);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API H RealChildWindowFromPoint(H, Point);
API H CreateMenu(void);
API int DestroyMenu(H);
API int GetMenuInfo(H, MenuInfo *);
API U DdeInitializeW(U *, void *, U, U);
API U DwmRegisterThumbnail(H, H, H *);
API U DwmSetIconicLivePreviewBitmap(H, H, const Point *, U);
API U SetWindowThemeAttribute(H, U, const void *, U);
API int BeginPanningFeedback(H);
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define FAILS(code, call, error) CHECK(code, !(call) && GetLastError() == (error))
int _fltused = 1;
static int painted(H dc, intptr_t data, int n) { return dc && data == 7 && n == 3; }
void mainCRTStartup(void) {
    // ---- palettes and regions ----
    H dc = CreateCompatibleDC(0), palette = CreateHalftonePalette(dc);
    uint8_t entry[2][4];
    CHECK(1, dc && palette && GetPaletteEntries(palette, 0, 1, entry[0]) == 1 && GetPaletteEntries(palette, 19, 1, entry[1]) == 1);
    CHECK(2, !entry[0][0] && entry[1][0] == 255 && entry[1][1] == 255 && entry[1][2] == 255);
    H round = CreateEllipticRgn(0, 0, 100, 60);
    CHECK(3, round && PtInRegion(round, 50, 30) && !PtInRegion(round, 2, 2) && !PtInRegion(round, 97, 57));
    static const Point frame[8] = {{0, 0}, {40, 0}, {40, 40}, {0, 40}, {10, 10}, {30, 10}, {30, 30}, {10, 30}};
    H ring = CreatePolyPolygonRgn(frame, (const int[]){4, 4}, 2, 1);
    CHECK(4, ring && PtInRegion(ring, 5, 20) && !PtInRegion(ring, 20, 20) && PtInRegion(ring, 35, 20));
    CHECK(5, GetMetaRgn(dc, round) == 0);
    // ---- what is not there ----
    FAILS(10, BeginPath(dc), 50);
    FAILS(11, EndPath(dc), 1003);
    CHECK(12, GetPath(dc, NULL, NULL, 0) == -1);
    FAILS(13, BeginPath(0x123456), 6);
    CHECK(14, SetICMMode(dc, 3) == 1 && SetICMMode(dc, 1) == 1 && !SetICMMode(dc, 2));
    W adjust[12];
    CHECK(15, GetColorAdjustment(dc, adjust) && adjust[0] == 24);
    // ---- widths and mapping ----
    int width;
    float exact;
    CHECK(20, GetCharWidth32W(dc, 'W', 'W', &width) && GetCharWidthFloatW(dc, 'W', 'W', &exact) && exact * 16 == (float)width);
    Point extent;
    CHECK(21, SetMapMode(dc, 8) && SetWindowExtEx(dc, 100, 50, NULL) && ScaleWindowExtEx(dc, 3, 1, 1, 2, &extent));
    CHECK(22, extent.x == 100 && extent.y == 50 && GetWindowExtEx(dc, &extent) && extent.x == 300 && extent.y == 25);
    CHECK(23, !ScaleWindowExtEx(dc, 1, 0, 1, 1, NULL) && SetMapMode(dc, 1));
    // ---- pictures of windows ----
    static const U header[10] = {40, 200, (U)-40, 1 | 32u << 16};
    U *pixels = NULL, drawn = 0;
    H bitmap = CreateDIBSection(dc, header, 0, (void **)&pixels, 0, 0);
    CHECK(30, bitmap && pixels && SelectObject(dc, bitmap));
    H parent = CreateWindowExW(0, L"STATIC", L"Title", 0x80000000, 0, 0, 200, 100, 0, 0, 0, NULL); // hidden
    CHECK(31, parent && DrawCaption(parent, dc, &(Rect){0, 0, 200, 40}, 1 | 8));
    for (U i = 1; i < 200 * 40; ++i) drawn += (pixels[i] ^ pixels[0]) << 8 != 0;
    CHECK(32, drawn > 10 && drawn < 4000); // a few pixels of text on one colour
    CHECK(33, GrayStringW(dc, 0, NULL, (intptr_t)L"grey", 0, 2, 2, 0, 0));
    CHECK(34, GrayStringW(dc, 0, (void *)painted, 7, 3, 5, 5, 0, 0) && !GrayStringW(dc, 0, (void *)painted, 8, 3, 5, 5, 0, 0));
    CHECK(35, PrintWindow(parent, dc, 0));
    FAILS(36, PrintWindow(0x7654321, dc, 0), 1400);
    H box = CreateWindowExW(0, L"BUTTON", L"", 0x50000007, 0, 0, 100, 80, parent, 1, 0, NULL); // a group box in front
    H inner = CreateWindowExW(0, L"BUTTON", L"", 0x50000000, 10, 20, 50, 20, parent, 2, 0, NULL);
    CHECK(37, box && inner && RealChildWindowFromPoint(0x7654321, (Point){1, 1}) == 0);
    // ---- menus, conversations, previews ----
    H menu = CreateMenu();
    MenuInfo info = {.size = sizeof info, .mask = 1 | 2, .max_height = 9};
    CHECK(40, menu && GetMenuInfo(menu, &info) && !info.max_height && !info.background);
    FAILS(41, GetMenuInfo(0, &info), 1401);
    U talk = 5;
    CHECK(42, DdeInitializeW(&talk, NULL, 0, 0) == 0x400f && !talk);
    H preview = 5;
    CHECK(43, DwmRegisterThumbnail(parent, parent, &preview) == 0x80263001u && !preview);
    CHECK(44, DwmSetIconicLivePreviewBitmap(parent, bitmap, NULL, 0) == 0x80263001u);
    CHECK(45, !SetWindowThemeAttribute(parent, 1, (const U[]){1, 1}, 8) && SetWindowThemeAttribute(0, 1, (const U[]){1, 1}, 8));
    CHECK(46, !BeginPanningFeedback(parent));
    DestroyMenu(menu), DestroyWindow(parent), DeleteDC(dc);
    DeleteObject(bitmap), DeleteObject(palette), DeleteObject(round), DeleteObject(ring);
    ExitProcess(0);
}
