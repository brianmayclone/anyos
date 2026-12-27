// SPDX-License-Identifier: MIT
// What terminal programs rely on: fonts of a fixed width, a hole in the clip
// that fills leave out, and list boxes filled with SendMessageA.
// Exit code 0, or the number of the line that failed. The argument 1, 2 or 3
// runs only that part.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct { int x, y; } Size;
typedef struct { int l, t, r, b; } Rect;
typedef struct { int height, ascent, descent, internal, external, average, maximum, weight, overhang, dx, dy;
                 uint8_t first, last, other, brk, italic, underlined, struck, family, charset; } Metrics;
typedef struct { unsigned size; int width, height; uint16_t planes, bits; unsigned rest[6]; } Bitmap;
API(void) ExitProcess(unsigned);
API(const char *) GetCommandLineA(void);
API(Handle) CreateCompatibleDC(Handle);
API(Handle) CreateDIBSection(Handle, const Bitmap *, unsigned, void **, Handle, unsigned);
API(Handle) SelectObject(Handle, Handle);
API(Handle) GetStockObject(int);
API(Handle) CreateSolidBrush(unsigned);
API(int) GdiFlush(void);
API(Handle) CreateFontA(int, int, int, int, int, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, const char *);
API(int) GetTextMetricsA(Handle, Metrics *);
API(int) GetTextExtentPoint32A(Handle, const char *, int, Size *);
API(int) ExcludeClipRect(Handle, int, int, int, int);
API(int) SelectClipRgn(Handle, Handle);
API(int) SaveDC(Handle);
API(int) RestoreDC(Handle, int);
API(int) Rectangle(Handle, int, int, int, int);
API(int) PatBlt(Handle, int, int, int, int, unsigned);
API(int) FillRect(Handle, const Rect *, Handle);
API(Handle) CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int, int, int, Handle, Handle, Handle, void *);
API(intptr_t) SendMessageA(Handle, unsigned, uintptr_t, intptr_t);
API(intptr_t) SendMessageW(Handle, unsigned, uintptr_t, intptr_t);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { SIDE = 40, BLACK = 0x00000042, WHITE = 0x00ff0062 };
static unsigned *pixels;
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static unsigned at(int x, int y) {
    GdiFlush();
    return pixels[y * SIDE + x] & 0xffffff;
}
static int extent(Handle dc, const char *text, int length) {
    Size s = {0};
    CHECK(GetTextExtentPoint32A(dc, text, length, &s));
    return s.x;
}
// The hole is 10..30 in both directions.
static int around(unsigned outside, unsigned inside) {
    return at(20, 5) == outside && at(20, 35) == outside && at(5, 20) == outside && at(35, 20) == outside &&
           at(9, 10) == outside && at(30, 29) == outside && at(10, 10) == inside && at(29, 29) == inside && at(20, 20) == inside;
}

static void fonts(Handle dc) {
    static const char *const fixed[] = {"Courier New", "Consolas", "Lucida Console", ""};
    Metrics m;
    for (int i = 0; i < 4; ++i) {
        SelectObject(dc, CreateFontA(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0x31, fixed[i]));
        CHECK(GetTextMetricsA(dc, &m));
        CHECK(!(m.family & 1)); // TMPF_FIXED_PITCH is set for variable widths
        CHECK(m.average == m.maximum && m.average > 0);
        CHECK(m.height == m.ascent + m.descent && m.height - m.internal == 16);
        CHECK(extent(dc, "iiiiiiiiii", 10) == extent(dc, "WWWWWWWWWW", 10));
        const int off = extent(dc, "iiiiiiiiii", 10) - 10 * m.average;
        CHECK(off >= -5 && off <= 5);
    }
    SelectObject(dc, GetStockObject(16)); // SYSTEM_FIXED_FONT
    CHECK(extent(dc, "iiii", 4) == extent(dc, "WWWW", 4));
    SelectObject(dc, CreateFontA(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0x22, "Segoe UI"));
    CHECK(GetTextMetricsA(dc, &m) && (m.family & 1));
    CHECK(extent(dc, "iiii", 4) < extent(dc, "WWWW", 4));
}
static void holes(Handle dc) {
    const Rect all = {0, 0, SIDE, SIDE};
    const unsigned red = 0xff0000, green = 0x00ff00;
    CHECK(PatBlt(dc, 0, 0, SIDE, SIDE, BLACK) && at(20, 20) == 0);
    CHECK(ExcludeClipRect(dc, 10, 10, 30, 30) == 3);
    CHECK(FillRect(dc, &all, CreateSolidBrush(0x0000ff)) && around(red, 0));
    CHECK(PatBlt(dc, 0, 0, SIDE, SIDE, WHITE) && around(0xffffff, 0));
    SelectObject(dc, CreateSolidBrush(green));
    SelectObject(dc, GetStockObject(8)); // NULL_PEN
    CHECK(Rectangle(dc, 0, 0, SIDE + 1, SIDE + 1) && around(green, 0));
    // The hole belongs to the saved state and leaves with the clip.
    const int saved = SaveDC(dc);
    CHECK(saved && SelectClipRgn(dc, 0));
    CHECK(PatBlt(dc, 0, 0, SIDE, SIDE, WHITE) && around(0xffffff, 0xffffff));
    CHECK(RestoreDC(dc, saved) && PatBlt(dc, 0, 0, SIDE, SIDE, BLACK) && around(0, 0xffffff));
    CHECK(SelectClipRgn(dc, 0));
}
static void lists(Handle parent) {
    char text[32] = {0};
    Handle list = CreateWindowExA(0, "ListBox", "", 0x50000000, 0, 0, 100, 100, parent, 1, 0, 0);
    CHECK(list);
    CHECK(SendMessageA(list, 0x180, 0, (intptr_t) "Default Settings") == 0);
    CHECK(SendMessageA(list, 0x181, 1, (intptr_t) "probe") == 1);
    CHECK(SendMessageA(list, 0x18a, 0, 0) == 16);
    CHECK(SendMessageA(list, 0x189, 0, (intptr_t)text) == 16 && same(text, "Default Settings"));
    CHECK(SendMessageA(list, 0x1a2, -1, (intptr_t) "probe") == 1);
    CHECK(SendMessageA(list, 0x18c, -1, (intptr_t) "pro") == 1);
    CHECK(SendMessageA(list, 0x189, 7, (intptr_t)text) == -1);
    uint16_t wide[32] = {0};
    CHECK(SendMessageW(list, 0x189, 1, (intptr_t)wide) == 5 && wide[0] == 'p' && wide[4] == 'e' && !wide[5]);
}
void mainCRTStartup(void) {
    const Bitmap info = {.size = 40, .width = SIDE, .height = -SIDE, .planes = 1, .bits = 32};
    Handle dc = CreateCompatibleDC(0);
    CHECK(dc);
    CHECK(SelectObject(dc, CreateDIBSection(dc, &info, 0, (void **)&pixels, 0, 0)) && pixels);
    // Without a window there is nobody to measure text, and widths are estimates.
    Handle parent = CreateWindowExA(0, "Static", "lists", 0x00cf0000, 0, 0, 200, 200, 0, 0, 0, 0);
    CHECK(parent);
    const char *line = GetCommandLineA();
    while (*line) ++line;
    while (line[-1] == ' ') --line;
    const char part = line[-1];
    const int all = part < '1' || part > '3';
    if (all || part == '1') fonts(dc);
    if (all || part == '2') holes(dc);
    if (all || part == '3') lists(parent);
    ExitProcess(0);
}
