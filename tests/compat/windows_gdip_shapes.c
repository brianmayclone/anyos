// SPDX-License-Identifier: MIT
// Paths, transforms, clips, gradients and pictures of GDI+ on a bitmap.
// The exit code is the number of the first check that failed.
typedef unsigned u32;
typedef void *H;
typedef struct { float x, y; } PointF;
typedef struct { float x, y, w, h; } RectF;
#define API __declspec(dllimport) int __stdcall
__declspec(dllimport) void __stdcall ExitProcess(u32);
API GdiplusStartup(H *, const void *, void *);
API GdipCreateBitmapFromScan0(int, int, int, int, void *, H *);
API GdipGetImageGraphicsContext(H, H *);
API GdipGraphicsClear(H, u32);
API GdipDeleteGraphics(H);
API GdipDisposeImage(H);
API GdipBitmapGetPixel(H, int, int, u32 *);
API GdipBitmapSetPixel(H, int, int, u32);
API GdipBitmapSetResolution(H, float, float);
API GdipGetImageHorizontalResolution(H, float *);
API GdipBitmapLockBits(H, const int *, u32, int, void *);
API GdipBitmapUnlockBits(H, void *);
API GdipImageRotateFlip(H, int);
API GdipCloneBitmapAreaI(int, int, int, int, int, H, H *);
API GdipCreateSolidFill(u32, H *);
API GdipCreateLineBrushFromRect(const RectF *, u32, u32, int, int, H *);
API GdipCreatePathGradientFromPath(H, H *);
API GdipSetPathGradientCenterColor(H, u32);
API GdipCreateHatchBrush(int, u32, u32, H *);
API GdipCreateTexture(H, int, H *);
API GdipDeleteBrush(H);
API GdipCreatePen1(u32, float, int, H *);
API GdipSetPenDashStyle(H, int);
API GdipDeletePen(H);
API GdipCreatePath(int, H *);
API GdipDeletePath(H);
API GdipAddPathLine(H, float, float, float, float);
API GdipAddPathEllipse(H, float, float, float, float);
API GdipAddPathRectangleI(H, int, int, int, int);
API GdipClosePathFigure(H);
API GdipGetPointCount(H, int *);
API GdipGetPathWorldBounds(H, RectF *, H, H);
API GdipTransformPath(H, H);
API GdipCreateMatrix2(float, float, float, float, float, float, H *);
API GdipDeleteMatrix(H);
API GdipFillPath(H, H, H);
API GdipFillRectangleI(H, H, int, int, int, int);
API GdipFillRectangle(H, H, float, float, float, float);
API GdipDrawPath(H, H, H);
API GdipDrawLineI(H, H, int, int, int, int);
API GdipDrawRectangleI(H, H, int, int, int, int);
API GdipSetSmoothingMode(H, int);
API GdipSetPixelOffsetMode(H, int);
API GdipSaveGraphics(H, u32 *);
API GdipRestoreGraphics(H, u32);
API GdipTranslateWorldTransform(H, float, float, int);
API GdipRotateWorldTransform(H, float, int);
API GdipScaleWorldTransform(H, float, float, int);
API GdipResetWorldTransform(H);
API GdipSetClipRectI(H, int, int, int, int, int);
API GdipSetClipPath(H, H, int);
API GdipResetClip(H);
API GdipGetVisibleClipBounds(H, RectF *);
API GdipCreateRegion(H *);
API GdipCreateRegionRect(const RectF *, H *);
API GdipCombineRegionPath(H, H, int);
API GdipGetRegionScansCount(H, int *, H);
API GdipFillRegion(H, H, H);
API GdipDeleteRegion(H);
API GdipDrawImageRectI(H, H, int, int, int, int);
API GdipDrawImagePoints(H, H, const PointF *, int);
API GdipCreateImageAttributes(H *);
API GdipSetImageAttributesWrapMode(H, int, u32, int);
API GdipDisposeImageAttributes(H);
API GdipDrawImageRectRectI(H, H, int, int, int, int, int, int, int, int, int, H, H, H);

int _fltused;
static int number;
static H picture, g, brush, pen, path;
static void check(int ok) {
    ++number;
    if (!ok) ExitProcess((u32)number);
}
#define OK(call) check((call) == 0)
static u32 at(int x, int y) {
    u32 c = 0;
    GdipBitmapGetPixel(picture, x, y, &c);
    return c;
}
static int close_to(u32 a, u32 b, int most) {
    for (int s = 0; s < 32; s += 8) {
        int d = (int)(a >> s & 255) - (int)(b >> s & 255);
        if (d > most || d < -most) return 0;
    }
    return 1;
}
static void fresh(void) { GdipGraphicsClear(g, 0xffffffff); }
#define WHITE 0xffffffffu
#define RED 0xffff0000u
#define BLUE 0xff0000ffu

static void shapes(void) { // 1 to 24
    OK(GdipCreatePath(0, &path));
    OK(GdipAddPathLine(path, 10, 10, 60, 10));
    OK(GdipAddPathLine(path, 60, 10, 60, 60));
    OK(GdipClosePathFigure(path));
    int count = 0;
    GdipGetPointCount(path, &count);
    check(count == 3);
    OK(GdipFillPath(g, brush, path));
    check(at(50, 20) == RED && at(20, 50) == WHITE && at(65, 20) == WHITE);
    H m;
    OK(GdipCreateMatrix2(0, 1, -1, 0, 100, 0, &m)); // a quarter turn
    OK(GdipTransformPath(path, m));
    RectF r = {0, 0, 0, 0};
    OK(GdipGetPathWorldBounds(path, &r, 0, 0));
    check(r.x == 40 && r.y == 10 && r.w == 50 && r.h == 50);
    GdipDeleteMatrix(m);
    GdipDeletePath(path);
    // Without smoothing whole numbers fill whole pixels, with it and the
    // offset of a half as well.
    fresh();
    OK(GdipFillRectangleI(g, brush, 10, 10, 5, 5));
    check(at(10, 10) == RED && at(14, 14) == RED && at(15, 14) == WHITE && at(9, 10) == WHITE);
    OK(GdipSetSmoothingMode(g, 4));
    OK(GdipSetPixelOffsetMode(g, 4));
    OK(GdipFillRectangle(g, brush, 20.5f, 20, 4, 4));
    check(close_to(at(20, 21), 0xffff8080, 2) && at(22, 22) == RED && close_to(at(24, 21), 0xffff8080, 2));
    OK(GdipSetPixelOffsetMode(g, 0));
    OK(GdipSetSmoothingMode(g, 3));
    // Lines
    fresh();
    OK(GdipDrawLineI(g, pen, 5, 5, 15, 5));
    check(at(5, 5) == BLUE && at(15, 5) == BLUE && at(16, 5) == WHITE && at(10, 6) == WHITE);
    OK(GdipDrawRectangleI(g, pen, 30, 30, 10, 10));
    check(at(30, 30) == BLUE && at(40, 40) == BLUE && at(40, 30) == BLUE && at(35, 35) == WHITE && at(41, 41) == WHITE);
}
static void world(void) { // 25 to 42
    u32 state = 0;
    fresh();
    OK(GdipSaveGraphics(g, &state));
    OK(GdipTranslateWorldTransform(g, 50, 50, 0));
    OK(GdipRotateWorldTransform(g, 90, 0));
    OK(GdipScaleWorldTransform(g, 2, 2, 0));
    OK(GdipFillRectangleI(g, brush, 0, 0, 10, 5)); // now 10 to the left and 20 down
    check(at(45, 65) == RED && at(55, 52) == WHITE && at(38, 55) == WHITE);
    OK(GdipSetClipRectI(g, 0, 0, 1, 1, 0));
    OK(GdipRestoreGraphics(g, state));
    OK(GdipFillRectangleI(g, brush, 80, 80, 2, 2));
    check(at(80, 80) == RED);
    // A round clip with a hole
    fresh();
    OK(GdipCreatePath(0, &path));
    GdipAddPathEllipse(path, 10, 10, 60, 60);
    GdipAddPathEllipse(path, 30, 30, 20, 20);
    OK(GdipSetClipPath(g, path, 0));
    OK(GdipFillRectangleI(g, brush, 0, 0, 100, 100));
    check(at(20, 40) == RED && at(40, 40) == WHITE && at(12, 12) == WHITE);
    RectF r = {0, 0, 0, 0};
    OK(GdipGetVisibleClipBounds(g, &r));
    check(r.x == 10 && r.y == 10 && r.w == 60 && r.h == 60);
    OK(GdipResetClip(g));
    check(1);
}
static void regions(void) { // 43 to 50
    H region;
    RectF box = {10, 10, 60, 60};
    int scans = 0;
    OK(GdipCreateRegionRect(&box, &region));
    OK(GdipGetRegionScansCount(region, &scans, 0));
    check(scans == 1);
    OK(GdipCombineRegionPath(region, path, 4)); // without the ring
    fresh();
    OK(GdipFillRegion(g, brush, region));
    check(at(11, 11) == RED && at(40, 40) == RED && at(20, 40) == WHITE && at(5, 5) == WHITE);
    GdipDeleteRegion(region);
    GdipDeletePath(path);
    fresh();
    OK(GdipFillRectangleI(g, brush, 0, 0, 1, 1)); // the clip is as before
    check(at(0, 0) == RED);
}
static void brushes(void) { // 51 to 65
    H b;
    RectF box = {0, 0, 100, 50};
    fresh();
    OK(GdipCreateLineBrushFromRect(&box, 0xff000000, 0xffffffff, 0, 0, &b));
    OK(GdipFillRectangleI(g, b, 0, 0, 100, 50));
    check(close_to(at(50, 10), 0xff808080, 3) && close_to(at(25, 40), 0xff404040, 3) && at(99, 10) > at(1, 10));
    GdipDeleteBrush(b);
    OK(GdipCreatePath(0, &path));
    GdipAddPathRectangleI(path, 0, 0, 80, 80);
    OK(GdipCreatePathGradientFromPath(path, &b));
    OK(GdipSetPathGradientCenterColor(b, RED));
    OK(GdipFillPath(g, b, path));
    check(close_to(at(40, 40), RED, 8) && close_to(at(20, 40), 0xffff8080, 8) && close_to(at(1, 40), 0xfffffafa, 8));
    GdipDeleteBrush(b);
    GdipDeletePath(path);
    OK(GdipCreateHatchBrush(0, RED, BLUE, &b)); // one line in eight
    OK(GdipFillRectangleI(g, b, 0, 0, 16, 16));
    check(at(3, 0) == RED && at(3, 1) == BLUE && at(3, 8) == RED);
    GdipDeleteBrush(b);
    OK(GdipSetPenDashStyle(pen, 1)); // three on, one off
    fresh();
    OK(GdipDrawLineI(g, pen, 0, 5, 40, 5));
    check(at(1, 5) == BLUE && at(3, 5) == WHITE && at(5, 5) == BLUE && at(7, 5) == WHITE);
    check(1);
}
typedef struct { u32 w, h; int stride, format; unsigned char *bits; __UINTPTR_TYPE__ more; } Data;
static void pictures(void) { // 66 and up
    H small, part, attributes, b;
    OK(GdipCreateBitmapFromScan0(4, 2, 0, 0x26200a, 0, &small));
    for (int i = 0; i < 8; ++i) GdipBitmapSetPixel(small, i % 4, i / 4, i % 4 < 2 ? RED : BLUE);
    OK(GdipBitmapSetResolution(small, 300, 300));
    float dpi = 0;
    OK(GdipGetImageHorizontalResolution(small, &dpi));
    check(dpi == 300);
    fresh();
    OK(GdipDrawImageRectI(g, small, 10, 10, 40, 20));
    check(at(12, 12) == RED && at(47, 27) == BLUE && at(50, 12) == WHITE && at(9, 12) == WHITE);
    PointF p[3] = {{100, 0}, {100, 40}, {80, 0}}; // a quarter turn
    OK(GdipDrawImagePoints(g, small, p, 3));
    check(close_to(at(90, 5), RED, 2) && close_to(at(90, 35), BLUE, 2) && at(75, 5) == WHITE);
    OK(GdipCreateImageAttributes(&attributes));
    OK(GdipSetImageAttributesWrapMode(attributes, 0, 0, 0));
    OK(GdipDrawImageRectRectI(g, small, 0, 60, 8, 2, 0, 0, 8, 2, 2, attributes, 0, 0));
    check(at(0, 60) == RED && at(2, 60) == BLUE && at(4, 60) == RED && at(6, 60) == BLUE);
    GdipDisposeImageAttributes(attributes);
    OK(GdipCreateTexture(small, 0, &b));
    OK(GdipFillRectangleI(g, b, 0, 80, 100, 10));
    check(at(0, 80) == RED && at(98, 88) == BLUE && at(97, 88) == RED);
    GdipDeleteBrush(b);
    OK(GdipImageRotateFlip(small, 1));
    Data d = {0, 0, 0, 0, 0, 0};
    OK(GdipBitmapLockBits(small, 0, 3, 0x21808, &d)); // 24 bits
    check(d.w == 2 && d.h == 4 && d.stride == 8 && d.bits[2] == 255 && d.bits[0] == 0 && d.bits[3 * d.stride] == 255);
    d.bits[0] = 255;
    OK(GdipBitmapUnlockBits(small, &d));
    u32 c = 0;
    OK(GdipCloneBitmapAreaI(0, 0, 1, 1, 0x26200a, small, &part));
    OK(GdipBitmapGetPixel(part, 0, 0, &c));
    check(c == 0xffff00ff);
    GdipDisposeImage(part);
    GdipDisposeImage(small);
}
void mainCRTStartup(void) {
    H token;
    struct { u32 version; H callback; int a, b; } input = {1, 0, 0, 0};
    if (GdiplusStartup(&token, &input, 0) || GdipCreateBitmapFromScan0(100, 100, 0, 0x26200a, 0, &picture) ||
        GdipGetImageGraphicsContext(picture, &g) || GdipCreateSolidFill(RED, &brush) || GdipCreatePen1(BLUE, 1, 2, &pen))
        ExitProcess(200);
    fresh();
    shapes();
    world();
    regions();
    brushes();
    pictures();
    GdipDeletePen(pen);
    GdipDeleteBrush(brush);
    OK(GdipDeleteGraphics(g));
    OK(GdipDisposeImage(picture));
    ExitProcess(0);
}
