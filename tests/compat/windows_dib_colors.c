// SPDX-License-Identifier: MIT
// Bitmaps with a color table: sections with 1, 4 and 8 bits, their table, and
// SetDIBits from 8, 24 and 32 bits. Exit code 0, or the number of the line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct {
    uint32_t size;
    int width, height;
    uint16_t planes, depth;
    uint32_t compression, bytes;
    int xppm, yppm;
    uint32_t used, important, colors[256];
} Info;
API(Handle) GetDC(Handle);
API(Handle) CreateCompatibleDC(Handle);
API(Handle) CreateCompatibleBitmap(Handle, int, int);
API(Handle) CreateDIBSection(Handle, const Info *, unsigned, uint8_t **, Handle, unsigned);
API(Handle) SelectObject(Handle, Handle);
API(int) DeleteObject(Handle);
API(unsigned) GetPixel(Handle, int, int);
API(unsigned) SetPixel(Handle, int, int, unsigned);
API(int) GdiFlush(void);
API(unsigned) GetDIBColorTable(Handle, unsigned, unsigned, uint32_t *);
API(unsigned) SetDIBColorTable(Handle, unsigned, unsigned, const uint32_t *);
API(int) SetDIBits(Handle, Handle, unsigned, unsigned, const void *, const Info *, unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static Info info;
static uint32_t table[256];
static uint8_t rows[4 * 3 * 4];

static unsigned swapped(uint32_t c) { return (c & 0xff00) | (c >> 16 & 255) | (c & 255) << 16; }

static void section(Handle dc, int depth, int top_down) {
    unsigned count = 1u << depth, last = count - 1;
    int stride = (9 * depth + 31) / 32 * 4, bit = 8 * depth;
    uint8_t *bits = 0;
    info.size = 40, info.width = 9, info.height = top_down ? -3 : 3;
    info.planes = 1, info.depth = (uint16_t)depth, info.used = 0;
    for (unsigned i = 0; i < count; ++i) info.colors[i] = (i * 37 & 255) << 16 | (255 - i) << 8 | i;
    Handle bitmap = CreateDIBSection(dc, &info, 0, &bits, 0, 0);
    CHECK(bitmap && bits);
    Handle old = SelectObject(dc, bitmap);
    CHECK(old && GetPixel(dc, 0, 0) == swapped(info.colors[0]));
    bits[stride * (top_down ? 0 : 2)] = 0xff;
    CHECK(GetPixel(dc, 0, 0) == swapped(info.colors[last]));
    // What GDI draws arrives as the number of the color.
    CHECK(SetPixel(dc, 8, 1, swapped(info.colors[1])) != ~0u && GdiFlush());
    CHECK(((unsigned)(bits[stride + bit / 8] >> (8 - depth - (bit & 7))) & last) == 1);
    CHECK(GetDIBColorTable(dc, 0, count, table) == count && table[1] == info.colors[1] && table[last] == info.colors[last]);
    // Another table shows the same numbers in other colors.
    CHECK(SetDIBColorTable(dc, 1, 1, &(uint32_t){0xff0000}) == 1 && GetPixel(dc, 8, 1) == 0xff);
    CHECK(!GetDIBColorTable(dc, count, 1, table));
    SelectObject(dc, old);
    CHECK(DeleteObject(bitmap));
}

static void copy(Handle screen, Handle dc, Handle bitmap, int depth, int top_down) {
    int bytes = depth / 8, stride = (4 * bytes + 3) & ~3;
    info.width = 4, info.height = top_down ? -3 : 3, info.depth = (uint16_t)depth, info.used = 0;
    for (unsigned i = 0; i < 256; ++i) info.colors[i] = i * 0x10101;
    for (int i = 0; i < 12 * bytes; ++i) rows[i / (4 * bytes) * stride + i % (4 * bytes)] = (uint8_t)(10 * (i / (4 * bytes) + 1) + i / bytes % 4);
    CHECK(SetDIBits(screen, bitmap, 0, 3, rows, &info, 0) == 3);
    Handle old = SelectObject(dc, bitmap);
    for (int y = 0; y < 3; ++y)
        for (int x = 0; x < 4; ++x) CHECK(GetPixel(dc, x, y) == 0x10101u * (unsigned)(10 * ((top_down ? y : 2 - y) + 1) + x));
    SelectObject(dc, old);
    if (top_down) return;
    // One row of several, counted from the last one.
    for (int i = 0; i < stride; ++i) rows[i] = 99;
    CHECK(SetDIBits(screen, bitmap, 1, 1, rows, &info, 0) == 1);
    old = SelectObject(dc, bitmap);
    CHECK(GetPixel(dc, 0, 1) == 0x636363 && GetPixel(dc, 0, 0) == 0x10101 * 30 && GetPixel(dc, 0, 2) == 0x10101 * 10);
    SelectObject(dc, old);
}

void mainCRTStartup(void) {
    Handle screen = GetDC(0), dc = CreateCompatibleDC(screen);
    CHECK(screen && dc);
    for (int round = 0; round < 40; ++round)
        for (int kind = 0; kind < 6; ++kind) section(dc, (const int[]){1, 4, 8}[kind / 2], kind & 1);
    Handle bitmap = CreateCompatibleBitmap(screen, 4, 3);
    CHECK(bitmap);
    for (int kind = 0; kind < 6; ++kind) copy(screen, dc, bitmap, (const int[]){8, 24, 32}[kind / 2], kind & 1);
    CHECK(!SetDIBits(screen, bitmap, 5, 1, rows, &info, 0));
    ExitProcess(0);
}
