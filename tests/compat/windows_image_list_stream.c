// SPDX-License-Identifier: MIT
// Image lists in a stream, as forms of Delphi programs carry them.
// Exit code 0, or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(U) GetPixel(H, int, int);
API(int) PatBlt(H, int, int, int, int, U);
API(H) CreateCompatibleDC(H);
API(H) CreateCompatibleBitmap(H, int, int);
API(H) SelectObject(H, H);
API(int) DeleteDC(H);
API(int) DeleteObject(H);
API(int) ImageList_Destroy(H);
API(int) ImageList_Draw(H, int, H, int, int, U);
API(int) ImageList_GetImageCount(H);
API(int) ImageList_GetIconSize(H, int *, int *);
API(U) ImageList_GetBkColor(H);
API(H) ImageList_Read(void *);
API(int) ImageList_Write(H, void *);
API(U) ImageList_ReadEx(U, void *, const void *, H *);
API(U) ImageList_WriteEx(H, U, void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

enum { W = 6, HIGH = 2, COUNT = 5, WHITE = 0xffffff };
static uint8_t data[8192];
static U size, at;
static U __stdcall no(void *self) { (void)self; return 1; }
static U __stdcall query(void *self, const void *iid, void **out) { (void)self, (void)iid; *out = 0; return 0x80004002; }
// A stream may give less than was asked for.
static U __stdcall take(void *self, uint8_t *to, U n, U *done) {
    (void)self;
    if (n > 1000) n = 1000;
    if (n > size - at) n = size - at;
    for (U i = 0; i < n; ++i) to[i] = data[at++];
    if (done) *done = n;
    return n ? 0 : 1;
}
static U __stdcall give(void *self, const uint8_t *from, U n, U *done) {
    (void)self;
    if (at + n > sizeof data) return 0x80030070;
    for (U i = 0; i < n; ++i) data[at++] = from[i];
    size = at;
    if (done) *done = n;
    return 0;
}
static void *const calls[] = {query, no, no, take, give};
static void *const *stream = calls;

static void add(U value, int bytes) { while (bytes--) data[size++] = (uint8_t)value, value >>= 8; }
static void bitmap_header(int bits, int colors) {
    add(0x4d42, 2), add(0, 4), add(0, 4), add(54 + 4 * colors, 4);
    add(40, 4), add(4 * W, 4), add(2 * HIGH, 4), add(1, 2), add(bits, 2), add(0, 4), add(0, 4), add(0, 4), add(0, 4), add(0, 4), add(0, 4);
}
static U color_of(int image) { return 0x102030u * (U)(image + 1); } // 0xRRGGBB
// Five images in rows of four, the bottom row first. The left column of each
// image is transparent, and image 4 has another color in its lower line.
static void build(int bits) {
    size = at = 0;
    add(0x4c49, 2), add(0x101, 2), add(COUNT, 2), add(8, 2), add(4, 2), add(W, 2), add(HIGH, 2), add(0x00332211, 4), add(bits | 1, 2);
    for (int i = 0; i < 4; ++i) add(0xffff, 2);
    const int colors = bits == 4 ? 16 : 0;
    bitmap_header(bits, colors);
    for (int i = 0; i < colors; ++i) add(i == 7 ? 0xff0000 : i < COUNT ? color_of(i) : 0, 4);
    for (int y = 2 * HIGH - 1; y >= 0; --y) {
        const U start = size;
        for (int x = 0; x < 4 * W; ++x) {
            const int image = y / HIGH * 4 + x / W, low = image == 4 && y % HIGH;
            const int index = image >= COUNT ? 0 : low ? 7 : image;
            if (bits == 24) add(low ? 0xff0000 : image < COUNT ? color_of(image) : 0, 3);
            else if (x & 1) data[size - 1] |= (uint8_t)index;
            else add((U)index << 4, 1);
        }
        while ((size - start) & 3) add(0, 1);
    }
    bitmap_header(1, 2);
    add(0, 4), add(WHITE, 4);
    for (int y = 0; y < 2 * HIGH; ++y) {
        U row = 0;
        for (int x = 0; x < 4 * W; x += W) row |= 0x800000u >> x;
        add(row >> 16, 1), add(row >> 8, 1), add(row, 1), add(0, 1);
    }
}
static U rgb(U color) { return (color & 255) << 16 | (color & 0xff00) | color >> 16; }
static int looks_right(H list) {
    int w = 0, h = 0, ok = 1;
    if (ImageList_GetImageCount(list) != COUNT || !ImageList_GetIconSize(list, &w, &h) || w != W || h != HIGH) return 0;
    if (ImageList_GetBkColor(list) != 0x00332211) return 0;
    const H screen = GetDC(0), dc = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, W, HIGH);
    const H old = SelectObject(dc, bitmap);
    for (int i = 0; i < COUNT; ++i) {
        PatBlt(dc, 0, 0, W, HIGH, 0xff0062);
        ok &= ImageList_Draw(list, i, dc, 0, 0, 1) != 0; // ILD_TRANSPARENT
        ok &= GetPixel(dc, 0, 0) == WHITE && GetPixel(dc, 0, 1) == WHITE;
        ok &= GetPixel(dc, 1, 0) == rgb(color_of(i)) && GetPixel(dc, W - 1, 0) == rgb(color_of(i));
        ok &= GetPixel(dc, 1, 1) == (i == 4 ? 0x0000ff : rgb(color_of(i)));
    }
    SelectObject(dc, old), DeleteObject(bitmap), DeleteDC(dc), ReleaseDC(0, screen);
    return ok;
}
void mainCRTStartup(void) {
    for (int bits = 4; bits <= 24; bits += 20) {
        build(bits);
        const U whole = size;
        H list = ImageList_Read(&stream);
        CHECK(list && at == whole);
        CHECK(looks_right(list));
        // Written and read again. Something behind it stays unread.
        size = at = 0;
        CHECK(ImageList_Write(list, &stream) && size > 100 && data[0] == 'I' && data[1] == 'L');
        CHECK(ImageList_Destroy(list));
        const U written = size;
        data[size++] = 77, at = 0;
        list = ImageList_Read(&stream);
        CHECK(list && at == written && looks_right(list) && ImageList_Destroy(list));
    }
    static const struct { U a; uint16_t b, c; uint8_t d[8]; }
        iid = {0x46eb5926, 0x582e, 0x4017, {0x9f, 0xdf, 0xe8, 0x99, 0x8d, 0xaa, 0x09, 0x50}}; // IImageList
    H list = 0;
    build(24);
    CHECK(!ImageList_ReadEx(1, &stream, &iid, &list) && list && looks_right(list));
    size = at = 0;
    CHECK(!ImageList_WriteEx(list, 1, &stream) && size > 100 && ImageList_Destroy(list));
    // Damaged: another mark, another version, an end too early, too many images.
    build(24), data[0] = 'X';
    CHECK(!ImageList_Read(&stream));
    build(24), data[2] = 9;
    CHECK(!ImageList_Read(&stream));
    build(24), size -= 1;
    CHECK(!ImageList_Read(&stream));
    build(24), data[4] = 9;
    CHECK(!ImageList_Read(&stream));
    build(24), data[28] = 0;
    CHECK(!ImageList_Read(&stream) && !ImageList_Read(0) && !ImageList_Write(0, &stream));
    ExitProcess(0);
}
