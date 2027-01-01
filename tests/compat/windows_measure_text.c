// SPDX-License-Identifier: MIT
// DrawText measures before a program has a window, in memory and on hidden
// controls. The exit code is 0 or the number of the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U style; H(__stdcall *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } WC;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(void) OutputDebugStringA(const char *);
API(H) GetModuleHandleW(const W *);
API(W) RegisterClassW(const WC *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(H) DefWindowProcW(H, U, H, H);
API(H) GetDC(H);
API(H) CreateCompatibleDC(H);
API(H) CreateDIBSection(H, const void *, U, void **, H, U);
API(int) GdiFlush(void);
API(int) DeleteDC(H);
API(int) ReleaseDC(H, H);
API(H) CreateFontW(int, int, int, int, int, U, U, U, U, U, U, U, U, const W *);
API(H) SelectObject(H, H);
API(int) DeleteObject(H);
API(int) GetTextExtentPoint32W(H, const W *, int, int *);
API(int) DrawTextW(H, const W *, int, int *, U);
API(int) DrawTextExW(H, W *, int, int *, U, void *);
API(int) DestroyWindow(H);
API(void *) GlobalAlloc(U, uintptr_t);
API(void *) GlobalReAlloc(void *, uintptr_t, U);
API(uintptr_t) GlobalSize(void *);
API(void *) GlobalFree(void *);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)

// Installer captions are sized on the display DC before the first window.
// Keep the font and wrapping constraint identical across both measurements.
typedef struct { int narrow[2], wide[2], wrapped[4]; } Caption;

// Log both sets of dimensions before comparing them. The exit code
// identifies the first mismatch even when several metrics changed.
static void report(const Caption *c) {
    int values[] = {c->narrow[0], c->narrow[1], c->wide[0], c->wide[1], c->wrapped[2], c->wrapped[3]};
    char line[96] = "WXE caption";
    unsigned at = 11;
    for (unsigned i = 0; i < 6; ++i) {
        char digits[10];
        unsigned count = 0, value = (unsigned)values[i];
        do {
            digits[count++] = '0' + value % 10;
            value /= 10;
        } while (value);
        line[at++] = i % 2 ? 'x' : ' ';
        while (count) line[at++] = digits[--count];
    }
    line[at++] = '\n';
    line[at] = 0;
    OutputDebugStringA(line);
}

static void caption(H font, Caption *out) {
    H dc = GetDC(0);
    CHECK(dc);
    H old = SelectObject(dc, font);
    CHECK(old && old != (H)-1);
    CHECK(GetTextExtentPoint32W(dc, L"iiii", 4, out->narrow));
    CHECK(GetTextExtentPoint32W(dc, L"WWWW", 4, out->wide));
    CHECK(out->narrow[0] > 0 && out->wide[0] > out->narrow[0]);
    CHECK(out->narrow[1] > 0 && out->wide[1] == out->narrow[1]);

    out->wrapped[2] = 100;
    int height = DrawTextW(dc, L"Für die Installation wird Platz benötigt", -1,
                           out->wrapped, 0x410); // DT_CALCRECT | DT_WORDBREAK
    CHECK(height > out->wide[1] && out->wrapped[3] == height);
    CHECK(out->wrapped[2] > 0 && out->wrapped[2] <= 100);
    CHECK(SelectObject(dc, old) == font);
    CHECK(ReleaseDC(0, dc));
}

// A capital H has a flat bottom at the baseline. At 16 px the built-in
// face has 16 pixels above and 4 below it. Check ink, not antialias weights.
static void baseline(H font) {
    enum { width = 32, height = 44 };
    const struct { U size; int w, h; W planes, bits; U rest[6]; } info =
        {.size = 40, .w = width, .h = -height, .planes = 1, .bits = 32};
    H dc = CreateCompatibleDC(0);
    CHECK(dc);
    void *bits = 0;
    H bitmap = CreateDIBSection(dc, &info, 0, &bits, 0, 0);
    CHECK(bitmap && bits);
    H old = SelectObject(dc, bitmap);
    H previous = SelectObject(dc, font);
    CHECK(old && previous);
    U *pixels = bits;
    for (int i = 0; i < width * height; ++i) pixels[i] = 0xffffffff;
    int rect[4] = {0, 0, width, height};
    CHECK(DrawTextW(dc, L"H\r\ng", 4, rect, 0) > 0);
    CHECK(GdiFlush());
    int bottom[2] = {-1, -1};
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x)
            if ((pixels[y * width + x] & 255) < 128) bottom[y >= 20] = y;
    CHECK(bottom[0] == 15);
    CHECK(bottom[1] >= 36 && bottom[1] < 40);
    CHECK(SelectObject(dc, previous) == font && SelectObject(dc, old) == bitmap);
    CHECK(DeleteObject(bitmap) && DeleteDC(dc));
}

static void measure(H dc) {
    static const int widths[] = {400, 0};
    CHECK(dc);
    for (int i = 0; i < 2; ++i) {
        // DT_CALCRECT | DT_NOCLIP | DT_WORDBREAK | DT_WORD_ELLIPSIS
        int r[4] = {17, 3, 17 + widths[i], 3}, height = DrawTextW(dc, L"Shortcut", 8, r, 0x40510);
        CHECK(height >= 8 && height <= 64);
        CHECK(r[0] == 17 && r[1] == 3 && r[3] == 3 + height && r[2] > 17 + 20 && r[2] < 17 + 200);
    }
    int one[4] = {0}, two[4] = {0};
    CHECK(DrawTextW(dc, L"One", 3, one, 0x400) && DrawTextW(dc, L"One\r\nTwo", 8, two, 0x400));
    CHECK(two[3] > one[3] && two[3] <= 3 * one[3]);
    // Programs made with Lazarus measure in a rectangle of 10000 by 10000,
    // also texts that are still empty.
    int wide[4] = {0, 0, 10000, 10000}, none[4] = {5, 6, 10000, 10000};
    CHECK(DrawTextW(dc, L"One", 3, wide, 0x460) == one[3] && wide[2] == one[2] && wide[3] == one[3]);
    CHECK(DrawTextW(dc, L"", 0, none, 0x460) >= 8 && none[2] == 5 && none[3] > 6 && none[3] <= 70);
    // Windows Forms measures with INT_MAX and margins for each side.
    static const U flags[] = {0x400, 0x420, 0x424, 0x426, 0x410, 0x8420};
    for (unsigned i = 0; i < sizeof flags / sizeof *flags; ++i) {
        W text[8] = L"One";
        struct { U size; int tab, left, right; U drawn; } margins = {20, 0, 3, 4, 0};
        int most[4] = {0, 0, 0x7fffffff, 0x7fffffff}, plain[4] = {-7, 2, 0x7fffffff, 0x7fffffff};
        CHECK(DrawTextExW(dc, text, 3, most, flags[i], &margins) == one[3]);
        CHECK(most[0] == 0 && most[1] == 0 && most[2] == one[2] + 7 && most[3] == one[3] && margins.drawn == 3);
        CHECK(DrawTextW(dc, text, 3, plain, flags[i]) == one[3]);
        CHECK(plain[0] == -7 && plain[1] == 2 && plain[2] == one[2] - 7 && plain[3] == one[3] + 2);
    }
    none[2] = none[3] = 10000;
    CHECK(DrawTextW(dc, L"", -1, none, 0x440) >= 8 && none[2] == 5 && none[3] == 6);
}

// Windows Forms makes one byte for the clipboard and lets it grow.
static void grow(void) {
    void *memory = GlobalAlloc(0x2042, 1);
    CHECK(memory);
    memory = GlobalReAlloc(memory, 300, 0x2042);
    CHECK(memory && GlobalSize(memory) >= 300 && !GlobalFree(memory));
}

// A negative size counts as none.
static void negative(const W *name, H instance) {
    static const U styles[] = {0x82000000, 0x02000000, 0x02cf0000};
    for (int i = 0; i < 9; ++i) {
        H window = CreateWindowExW(0, name, L"", styles[i % 3], 0, 0, i < 6 ? -5 : 100, i >= 3 ? -3 : 25, 0, 0, instance, 0);
        CHECK(window && DestroyWindow(window));
    }
    // CW_USEDEFAULT as the width chooses both.
    H window = CreateWindowExW(0, name, L"", 0x02cf0000, (int)0x80000000, 0, (int)0x80000000, -1, 0, 0, instance, 0);
    CHECK(window && DestroyWindow(window));
}

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    grow();
    H font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Segoe UI");
    CHECK(font);
    Caption before = {0}, after = {0};
    caption(font, &before);
    baseline(font);
    measure(CreateCompatibleDC(0));
    WC c = {.proc = DefWindowProcW, .inst = instance, .name = L"Measure"};
    CHECK(RegisterClassW(&c));
    negative(c.name, instance);
    H main = CreateWindowExW(0, c.name, L"", 0x84ca0000, 300, 300, 0, 0, 0, 0, instance, 0); // without a size
    CHECK(main);
    measure(CreateCompatibleDC(0));
    H top = CreateWindowExW(0, c.name, L"", 0x00cf0000, 60, 60, 300, 200, main, 0, instance, 0);
    H list = CreateWindowExW(0, L"LISTBOX", L"", 0x40210151, 0, 0, 200, 90, top, 0, instance, 0);
    CHECK(top && list);
    caption(font, &after);
    baseline(font);
    report(&before);
    report(&after);
    for (int i = 0; i < 2; ++i) {
        CHECK(before.narrow[i] == after.narrow[i]);
        CHECK(before.wide[i] == after.wide[i]);
    }
    for (int i = 0; i < 4; ++i) CHECK(before.wrapped[i] == after.wrapped[i]);
    CHECK(DeleteObject(font));
    measure(GetDC(list));
    measure(CreateCompatibleDC(0));
    ExitProcess(0);
}
