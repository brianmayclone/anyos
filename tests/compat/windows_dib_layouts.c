// SPDX-License-Identifier: MIT
// Bitmap sections in every layout: 24 and 32 bits, first or last row on top.
// What the program writes shows in GDI, and what GDI and GDI+ draw shows in
// the memory of the program. Exit code 0, or the number of the line.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef struct { int l, t, r, b; } Rect;
typedef struct {
    uint32_t size;
    int width, height;
    uint16_t planes, depth;
    uint32_t compression, bytes;
    int xppm, yppm;
    uint32_t used, important;
} Header;
typedef struct {
    int type, width, height, stride;
    uint16_t planes, depth;
    uint8_t *bits;
    Header info;
    uint32_t masks[3];
    H section;
    uint32_t offset;
} Section;
API(H) CreateCompatibleDC(H);
API(H) CreateCompatibleBitmap(H, int, int);
API(H) CreateDIBSection(H, const Header *, unsigned, uint8_t **, H, unsigned);
API(H) SelectObject(H, H);
API(int) DeleteObject(H);
API(int) DeleteDC(H);
API(int) BitBlt(H, int, int, int, int, H, int, int, unsigned);
API(unsigned) GetPixel(H, int, int);
API(unsigned) SetPixel(H, int, int, unsigned);
API(H) CreateSolidBrush(unsigned);
API(int) FillRect(H, const Rect *, H);
API(int) GetObjectW(H, int, void *);
API(unsigned) SetBkColor(H, unsigned);
API(int) ExtTextOutW(H, int, int, unsigned, const Rect *, const uint16_t *, unsigned, const int *);
API(int) GdiFlush(void);
API(int) GdiplusStartup(H *, const void *, void *);
API(int) GdipCreateFromHDC(H, void **);
API(int) GdipCreateSolidFill(uint32_t, void **);
API(int) GdipFillRectangleI(void *, void *, int, int, int, int);
API(int) GdipDeleteGraphics(void *);
API(int) GdipDeleteBrush(void *);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { W = 21, HEIGHT = 9, COPY = 0xcc0020 }; // 63 bytes of pixels in a row of 64

static uint8_t *at(uint8_t *bits, int depth, int bottom_up, int x, int y) {
    int stride = (W * (depth / 8) + 3) & ~3;
    return bits + stride * (bottom_up ? HEIGHT - 1 - y : y) + x * (depth / 8);
}
// The color as COLORREF, red in the low byte.
static unsigned color(const uint8_t *p) { return p[2] | p[1] << 8 | p[0] << 16; }

static void layout(H screen, int depth, int bottom_up) {
    Header h = {.size = sizeof h, .width = W, .height = bottom_up ? HEIGHT : -HEIGHT, .planes = 1, .depth = (uint16_t)depth};
    uint8_t *bits = NULL;
    H dc = CreateCompatibleDC(screen), bitmap = CreateDIBSection(dc, &h, 0, &bits, 0, 0);
    CHECK(dc && bitmap && bits);
    Section s = {0};
    CHECK(GetObjectW(bitmap, sizeof s, &s) == sizeof s);
    CHECK(s.width == W && s.height == HEIGHT && s.depth == depth && s.bits == bits);
    CHECK(s.stride == ((W * (depth / 8) + 3) & ~3));
    CHECK(s.info.depth == depth && s.info.width == W && s.info.bytes == (uint32_t)s.stride * HEIGHT);
    H old = SelectObject(dc, bitmap);
    CHECK(old);
    // From the program to GDI.
    uint8_t *p = at(bits, depth, bottom_up, 20, 1);
    p[0] = 0x11, p[1] = 0x22, p[2] = 0x33;
    CHECK(GetPixel(dc, 20, 1) == 0x112233);
    H copy = CreateCompatibleDC(screen), plain = CreateCompatibleBitmap(screen, W, HEIGHT);
    H other = SelectObject(copy, plain);
    CHECK(copy && plain && other);
    p[0] = 0x44;
    CHECK(BitBlt(copy, 0, 0, W, HEIGHT, dc, 0, 0, COPY) && GetPixel(copy, 20, 1) == 0x442233);
    // From GDI to the program, without losing what is there.
    H brush = CreateSolidBrush(0x0000ff);
    CHECK(FillRect(dc, &(Rect){2, 2, 5, 4}, brush) && GdiFlush());
    CHECK(color(at(bits, depth, bottom_up, 2, 2)) == 0x0000ff && color(at(bits, depth, bottom_up, 4, 3)) == 0x0000ff);
    CHECK(!color(at(bits, depth, bottom_up, 5, 3)) && !color(at(bits, depth, bottom_up, 4, 4)) && color(p) == 0x442233);
    CHECK(SetPixel(dc, 0, 8, 0x00ff00) == 0x00ff00 && color(at(bits, depth, bottom_up, 0, 8)) == 0x00ff00);
    CHECK(SetPixel(copy, 7, 0, 0xff0000) != ~0u && BitBlt(dc, 0, 0, 8, 1, copy, 0, 0, COPY));
    CHECK(color(at(bits, depth, bottom_up, 7, 0)) == 0xff0000);
    // The background of a text stays, also with a distance for each letter.
    SetBkColor(dc, 0x00ffff);
    CHECK(ExtTextOutW(dc, 0, 0, 2, &(Rect){0, 0, W, HEIGHT}, (const uint16_t *)u"..", 2, (const int[]){3, 3}));
    CHECK(color(at(bits, depth, bottom_up, 20, 0)) == 0x00ffff && color(p) == 0x00ffff);
    // GDI+ draws directly, the end of the drawing brings it to the program.
    void *graphics = NULL, *fill = NULL;
    CHECK(!GdipCreateFromHDC(dc, &graphics) && !GdipCreateSolidFill(0xff102030, &fill));
    CHECK(!GdipFillRectangleI(graphics, fill, 1, 1, 6, 3) && GetPixel(dc, 3, 2) == 0x302010);
    CHECK(!GdipFillRectangleI(graphics, fill, 10, 5, 6, 3));
    CHECK(!GdipDeleteGraphics(graphics) && !GdipDeleteBrush(fill));
    CHECK(color(at(bits, depth, bottom_up, 3, 2)) == 0x302010 && color(at(bits, depth, bottom_up, 12, 6)) == 0x302010);
    CHECK(color(at(bits, depth, bottom_up, 20, 8)) == 0x00ffff);
    SelectObject(dc, old), SelectObject(copy, other);
    CHECK(DeleteObject(brush) && DeleteObject(plain) && DeleteObject(bitmap) && DeleteDC(copy) && DeleteDC(dc));
}
void mainCRTStartup(void) {
    struct { uint32_t version; void *callback; int threads, codecs; } input = {1, 0, 0, 0};
    H token, screen = GetDC(0);
    CHECK(screen && !GdiplusStartup(&token, &input, NULL));
    for (int round = 0; round < 40; ++round) // more than the table of bitmaps holds
        for (int kind = 0; kind < 4; ++kind) layout(screen, kind & 1 ? 24 : 32, kind >> 1);
    ReleaseDC(0, screen);
    ExitProcess(0);
}
