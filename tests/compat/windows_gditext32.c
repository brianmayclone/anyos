// SPDX-License-Identifier: MIT
// Compare counted code page 1252 with UTF-16 on a real PE32 popup DC.
#include <stdint.h>
typedef uintptr_t H;
typedef struct { int l, t, r, b; } Rect;
typedef struct { int a; unsigned b; int c; } ABC;
typedef struct { float a, b, c; } ABCFloat;
typedef struct { int height, ascent, descent, internal, rest[11]; } TextMetricW;
int _fltused = 1;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int DestroyWindow(H);
API H GetDC(H);
API int ReleaseDC(H, H);
API int DrawTextA(H, const char *, int, Rect *, unsigned);
API int DrawTextW(H, const uint16_t *, int, Rect *, unsigned);
API int TextOutA(H, int, int, const char *, int);
API int TextOutW(H, int, int, const uint16_t *, int);
API int GdiFlush(void);
API int GetTextExtentPoint32W(H, const uint16_t *, int, int *);
API unsigned GetGlyphIndicesW(H, const uint16_t *, int, uint16_t *, unsigned);
API int GetCharABCWidthsA(H, unsigned, unsigned, ABC *);
API int GetCharABCWidthsW(H, unsigned, unsigned, ABC *);
API int GetCharABCWidthsFloatA(H, unsigned, unsigned, ABCFloat *);
API int GetCharABCWidthsFloatW(H, unsigned, unsigned, ABCFloat *);
API int GetCharWidthI(H, unsigned, unsigned, const uint16_t *, int *);
API H CreateFontW(int, int, int, int, int, unsigned, unsigned, unsigned, unsigned,
                  unsigned, unsigned, unsigned, unsigned, const uint16_t *);
API H SelectObject(H, H);
API int GetTextMetricsW(H, TextMetricW *);
API int DeleteObject(H);

static H __stdcall window_proc(H hwnd, unsigned msg, H w, H l) {
    (void)hwnd;
    (void)w;
    (void)l;
    return msg == 0x81;
}

static int compare(H dc, const char *s, int n, const uint16_t *wide, unsigned flags) {
    Rect a = {5, 6, 5, 6}, w = a;
    int height = DrawTextW(dc, wide, -1, &w, flags);
    return height > 0 && w.r > 5 && w.b > 6 && DrawTextA(dc, s, n, &a, flags) == height &&
           a.l == 5 && a.t == 6 && a.r == w.r && a.b == w.b;
}

static void check_widths(H dc) {
    ABC a[3], w[3];
    ABCFloat fa[3], fw[3];
    if (!GetCharABCWidthsA(dc, 'H', 'J', a) || !GetCharABCWidthsW(dc, 'H', 'J', w)) ExitProcess(22);
    if (!GetCharABCWidthsFloatA(dc, 'H', 'J', fa) || !GetCharABCWidthsFloatW(dc, 'H', 'J', fw)) ExitProcess(23);
    // Request glyphs out of character order to exercise the index array.
    static const uint16_t text[] = L"IJH";
    uint16_t ids[3];
    int widths[3];
    if (GetGlyphIndicesW(dc, text, 3, ids, 1) != 3 || !GetCharWidthI(dc, 0, 3, ids, widths)) ExitProcess(24);
    for (int i = 0; i < 3; ++i) {
        int size[2], single, j = text[i] - 'H';
        if (!GetTextExtentPoint32W(dc, text + i, 1, size) || size[0] <= 0) ExitProcess(25);
        if (a[j].a + (int)a[j].b + a[j].c != size[0] || w[j].a + (int)w[j].b + w[j].c != size[0]) ExitProcess(26);
        if (fa[j].a + fa[j].b + fa[j].c != size[0] || fw[j].a + fw[j].b + fw[j].c != size[0]) ExitProcess(27);
        if (ids[i] == 0xffff || widths[i] != size[0] ||
            !GetCharWidthI(dc, ids[i], 1, 0, &single) || single != widths[i]) ExitProcess(28);
    }
    if (GetCharABCWidthsA(dc, 'J', 'H', a) || GetCharABCWidthsW(dc, 'J', 'H', w) ||
        GetCharABCWidthsFloatA(dc, 'J', 'H', fa) || GetCharABCWidthsFloatW(dc, 'J', 'H', fw)) ExitProcess(29);
    if (GetCharABCWidthsA(dc, 256, 256, a) || GetCharABCWidthsW(dc, 65536, 65536, w) ||
        GetCharABCWidthsFloatA(dc, 256, 256, fa) || GetCharABCWidthsFloatW(dc, 65536, 65536, fw)) ExitProcess(30);
    if (GetCharWidthI(dc, 0, 3, ids, 0)) ExitProcess(31);
    int space[2];
    if (!GetTextExtentPoint32W(dc, L" ", 1, space) || !GetCharABCWidthsW(dc, ' ', ' ', w) ||
        w->b || w->a + w->c != space[0]) ExitProcess(32);
}

static void check_inter(H dc, int height, int ascent, int descent, int internal) {
    H font = CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Inter");
    if (!font) ExitProcess(33);
    H old = SelectObject(dc, font);
    if (!old || old == UINT32_MAX) ExitProcess(34);
    TextMetricW m;
    int ok = GetTextMetricsW(dc, &m);
    if (SelectObject(dc, old) != font || !DeleteObject(font)) ExitProcess(35);
    if (!ok) ExitProcess(36);
    if (m.height != ascent + descent || m.ascent != ascent || m.descent != descent ||
        m.internal != internal) ExitProcess(height < 0 ? 37 : 38);
}

void mainCRTStartup(void) {
    static const char name[] = "GdiText32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 320, 140, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    H dc = GetDC(h);
    if (!dc) ExitProcess(12);
    static const char label[] = "Gr\xfc\xdf" "e &Men\xfc";
    static const uint16_t wide[] = L"Gr\u00fc\u00dfe &Men\u00fc";
    if (!compare(dc, label, -1, wide, 0x420)) ExitProcess(13);
    if (!compare(dc, label, 5, L"Gr\u00fc\u00dfe", 0xc20)) ExitProcess(14);
    if (!compare(dc, label, sizeof label - 1, wide, 0xc20)) ExitProcess(15);
    Rect r = {8, 8, 300, 36};
    if (!DrawTextA(dc, label, -1, &r, 0x25) || !TextOutA(dc, 8, 44, label, sizeof label - 1) ||
        !TextOutW(dc, 8, 72, wide, sizeof wide / sizeof *wide - 1)) ExitProcess(16);
    if (DrawTextA(dc, label, -2, &r, 0) || DrawTextA(dc, label, -1, 0, 0) ||
        TextOutA(dc, 0, 0, label, -1) || TextOutA(dc, 0, 0, 0, 1) ||
        !TextOutA(dc, 0, 0, label, 0)) ExitProcess(17);
    char counted[75];
    uint16_t reference[76];
    for (unsigned i = 0; i < 75; ++i) {
        counted[i] = (char)0xfc;
        reference[i] = 0xfc;
    }
    reference[75] = 0;
    if (!compare(dc, counted, sizeof counted, reference, 0xc20)) ExitProcess(18);
    check_widths(dc);
    check_inter(dc, -16, 16, 4, 4);
    check_inter(dc, 16, 13, 3, 3);
    if (!GdiFlush() || !ReleaseDC(h, dc)) ExitProcess(19);
    if (TextOutA(dc, 0, 0, label, 7) || DrawTextA(dc, label, -1, &r, 0x420)) ExitProcess(20);
    if (!DestroyWindow(h)) ExitProcess(21);
    ExitProcess(0);
}
