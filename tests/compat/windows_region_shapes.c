// SPDX-License-Identifier: MIT
// Polygon, round and elliptic regions, checked by the pixels that FillRgn and
// FrameRgn paint into a bitmap, regions as a clip and as the invalid part of a
// window, and the character set of the font.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __SIZE_TYPE__ H;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
#define OS __declspec(dllimport)
OS __declspec(noreturn) void __stdcall ExitProcess(u32);
OS H __stdcall CreateCompatibleDC(H);
OS H __stdcall CreateDIBSection(H, const void *, u32, void **, H, u32);
OS H __stdcall SelectObject(H, H);
OS H __stdcall CreateSolidBrush(u32);
OS int __stdcall DeleteObject(H);
OS int __stdcall GetRgnBox(H, Rect *);
OS int __stdcall PtInRegion(H, int, int);
OS H __stdcall CreateRectRgn(int, int, int, int);
OS H __stdcall CreatePolygonRgn(const Point *, int, int);
OS H __stdcall CreateRoundRectRgn(int, int, int, int, int, int);
OS H __stdcall CreateEllipticRgn(int, int, int, int);
OS int __stdcall FillRgn(H, H, H);
OS int __stdcall FrameRgn(H, H, H, int, int);
OS int __stdcall ExtSelectClipRgn(H, H, int);
OS int __stdcall GetClipBox(H, Rect *);
OS int __stdcall GetTextCharsetInfo(H, u32 *, u32);
OS H __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, H, H, H, void *);
OS int __stdcall ValidateRect(H, const Rect *);
OS int __stdcall InvalidateRgn(H, H, int);
OS int __stdcall GetUpdateRect(H, Rect *, int);

enum { SIDE = 64 };
static u32 *pixels;
static H dc, brush;
static u32 painted(void) {
    u32 n = 0;
    for (u32 i = 0; i < SIDE * SIDE; ++i) n += (pixels[i] & 0xffffff) != 0, pixels[i] = 0;
    return n;
}
static int same(const Rect *r, int l, int t, int right, int b) {
    return r->left == l && r->top == t && r->right == right && r->bottom == b;
}
static u32 inside(H region) {
    u32 n = 0;
    for (int y = 0; y < SIDE; ++y) for (int x = 0; x < SIDE; ++x) n += PtInRegion(region, x, y) != 0;
    return n;
}
void mainCRTStartup(void) {
    static const struct { u32 size; int w, h; u16 planes, bits; u32 rest[6]; } header = {40, SIDE, -SIDE, 1, 32, {0}};
    static const Point corner[3] = {{10, 10}, {50, 10}, {10, 50}};
    Rect r;
    dc = CreateCompatibleDC(0);
    H sheet = CreateDIBSection(dc, &header, 0, (void **)&pixels, 0, 0);
    if (!dc || !sheet || !pixels || !SelectObject(dc, sheet)) ExitProcess(1);
    brush = CreateSolidBrush(0x336699);
    painted();

    H triangle = CreatePolygonRgn(corner, 3, 1);
    if (!triangle || GetRgnBox(triangle, &r) != 3 || !same(&r, 10, 10, 50, 50)) ExitProcess(2);
    if (!PtInRegion(triangle, 12, 12) || PtInRegion(triangle, 45, 45)) ExitProcess(3);
    if (CreatePolygonRgn(corner, 1, 1) || CreatePolygonRgn(corner, 3, 3)) ExitProcess(4);
    if (!FillRgn(dc, triangle, brush) || !(pixels[12 * SIDE + 12] & 0xffffff) || (pixels[45 * SIDE + 45] & 0xffffff)) ExitProcess(5);
    if (painted() != inside(triangle)) ExitProcess(6);

    H round = CreateRoundRectRgn(4, 4, 45, 35, 16, 16);
    if (!round || GetRgnBox(round, &r) != 3 || !same(&r, 4, 4, 44, 34) || PtInRegion(round, 4, 4) || !PtInRegion(round, 24, 4)) ExitProcess(7);
    H circle = CreateEllipticRgn(0, 0, 41, 41);
    u32 area = circle ? inside(circle) : 0; // a circle with a radius of 20 has 1257
    if (area < 1200 || area > 1310) ExitProcess(8);

    // A frame leaves the middle alone.
    H box = CreateRectRgn(10, 10, 40, 30);
    if (!FrameRgn(dc, box, brush, 2, 3) || (pixels[20 * SIDE + 25] & 0xffffff) || !(pixels[10 * SIDE + 25] & 0xffffff)) ExitProcess(9);
    if (painted() != 30 * 20 - 26 * 14) ExitProcess(10);

    H left = CreateRectRgn(0, 0, 20, SIDE);
    if (ExtSelectClipRgn(dc, box, 5) != 2 || ExtSelectClipRgn(dc, left, 1) != 2 || !GetClipBox(dc, &r) || !same(&r, 10, 10, 20, 30)) ExitProcess(11);
    if (!ExtSelectClipRgn(dc, 0, 5) || ExtSelectClipRgn(dc, 0, 1)) ExitProcess(12);

    u32 signature[6];
    if (GetTextCharsetInfo(dc, signature, 0) != 0 || !(signature[4] & 1) || GetTextCharsetInfo(dc, 0, 0) != 0) ExitProcess(13);
    if (GetTextCharsetInfo(0, 0, 0) != 1) ExitProcess(14);

    H window = CreateWindowExW(0, L"STATIC", L"regions", 0x10cf0000, 50, 50, 300, 200, 0, 0, 0, 0);
    if (!window || !ValidateRect(window, 0) || !InvalidateRgn(window, box, 0)) ExitProcess(15);
    if (!GetUpdateRect(window, &r, 0) || !same(&r, 10, 10, 40, 30)) ExitProcess(16);
    ExitProcess(0);
}
