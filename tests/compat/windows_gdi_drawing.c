// SPDX-License-Identifier: MIT
// GDI: curves, regions, large fonts, text by glyph and embedded fonts.
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
#include <stdlib.h>

static int failures, checks;
static void check(int ok, const char *what) {
    ++checks;
    if (ok) return;
    ++failures;
    printf("FAIL %s (error %lu)\n", what, GetLastError());
}
static int dots;
static void CALLBACK dot(int x, int y, LPARAM data) {
    if (x == dots && y == dots / 2 + 5) ++*(int *)data;
    ++dots;
}
static int inked(HDC dc, int l, int t, int r, int b) {
    int n = 0;
    for (int y = t; y < b; ++y)
        for (int x = l; x < r; ++x) n += GetPixel(dc, x, y) != RGB(255, 255, 255);
    return n;
}

typedef struct { BYTE *data; ULONG size, room, at; } Store;
static ULONG WINAPIV save(void *stream, const void *from, ULONG n) {
    Store *s = stream;
    if (s->size + n > s->room) {
        BYTE *more = realloc(s->data, s->room = (s->size + n) * 2);
        if (!more) return 0;
        s->data = more;
    }
    memcpy(s->data + s->size, from, n);
    s->size += n;
    return n;
}
typedef LONG(WINAPI *Embed)(HDC, ULONG, ULONG, ULONG *, ULONG *, ULONG(WINAPIV *)(void *, const void *, ULONG), void *, const USHORT *, USHORT, USHORT, void *);
typedef LONG(WINAPI *EmbeddingType)(HDC, ULONG *);

static void drawing(HDC dc) {
    RECT all = {0, 0, 200, 200};
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    HRGN box = CreateRectRgn(10, 10, 40, 40), ring = CreateRectRgn(20, 20, 30, 30);
    CombineRgn(box, box, ring, RGN_DIFF);
    check(FillRgn(dc, box, red) && GetPixel(dc, 12, 12) == RGB(255, 0, 0) && GetPixel(dc, 25, 25) == RGB(255, 255, 255), "FillRgn");
    check(GetPixel(dc, 40, 40) == RGB(255, 255, 255), "FillRgn stays in the region");
    DWORD bytes = GetRegionData(box, 0, 0);
    RGNDATA *data = malloc(bytes);
    check(bytes && GetRegionData(box, bytes, data) == bytes && data->rdh.nCount == 4, "GetRegionData");
    HRGN copy = ExtCreateRegion(0, bytes, data);
    check(copy && EqualRgn(copy, box), "ExtCreateRegion");
    XFORM twice = {2, 0, 0, 2, 5, 0};
    HRGN big = ExtCreateRegion(&twice, bytes, data);
    RECT r;
    check(big && GetRgnBox(big, &r) == COMPLEXREGION && r.left == 25 && r.top == 20 && r.right == 85 && r.bottom == 80, "ExtCreateRegion with a matrix");
    free(data);
    SelectObject(dc, red);
    OffsetRgn(ring, 100, 0);
    check(PaintRgn(dc, ring) && GetPixel(dc, 125, 25) == RGB(255, 0, 0), "PaintRgn");
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));

    POINT curve[7] = {{10, 100}, {10, 20}, {90, 20}, {90, 100}, {90, 180}, {190, 180}, {190, 100}};
    check(PolyBezier(dc, curve, 7) && GetPixel(dc, 50, 40) == 0 && GetPixel(dc, 140, 160) == 0, "PolyBezier");
    check(GetPixel(dc, 50, 100) == RGB(255, 255, 255) && !PolyBezier(dc, curve, 5), "PolyBezier wants 3n + 1 points");
    POINT here;
    MoveToEx(dc, 10, 190, 0);
    POINT line[2] = {{10, 195}, {60, 195}};
    check(PolylineTo(dc, line, 2) && GetPixel(dc, 30, 195) == 0 && GetCurrentPositionEx(dc, &here) && here.x == 60 && here.y == 195, "PolylineTo");
    MoveToEx(dc, 10, 100, 0);
    check(PolyBezierTo(dc, curve + 1, 3) && GetCurrentPositionEx(dc, &here) && here.x == 90 && here.y == 100, "PolyBezierTo");
    int good = 0;
    check(LineDDA(0, 5, 20, 15, dot, (LPARAM)&good) && dots == 20 && good >= 10, "LineDDA");

    int level = SaveDC(dc);
    IntersectClipRect(dc, 0, 0, 10, 10);
    check(OffsetClipRgn(dc, 50, 60) == SIMPLEREGION && GetClipBox(dc, &r) == SIMPLEREGION && r.left == 50 && r.top == 60 && r.right == 60, "OffsetClipRgn");
    RestoreDC(dc, level);
    POINT old;
    check(OffsetViewportOrgEx(dc, 7, 8, &old) && !old.x && !old.y && GetViewportOrgEx(dc, &old) && old.x == 7 && old.y == 8, "OffsetViewportOrgEx");
    SetViewportOrgEx(dc, 0, 0, 0);
    check(SetROP2(dc, R2_NOTXORPEN) == R2_COPYPEN && GetROP2(dc) == R2_NOTXORPEN && SetROP2(dc, R2_COPYPEN) == R2_NOTXORPEN, "ROP2");
    DeleteObject(box), DeleteObject(ring), DeleteObject(copy), DeleteObject(big);
    SelectObject(dc, GetStockObject(WHITE_BRUSH));
    DeleteObject(red);
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
}

static void text(HDC dc) {
    static const WCHAR word[] = L"Wörter";
    SIZE at20, at1000, part;
    HFONT small = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Arial"), large = CreateFontW(-1000, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Arial");
    check(small && large, "a font of 1000 pixels");
    HGDIOBJ before = SelectObject(dc, large);
    TEXTMETRICW m;
    check(GetTextExtentPoint32W(dc, word, 6, &at1000) && GetTextMetricsW(dc, &m) && m.tmHeight - m.tmInternalLeading > 900, "its metrics");
    SelectObject(dc, small);
    check(GetTextExtentPoint32W(dc, word, 6, &at20) && abs((int)at1000.cx - (int)at20.cx * 50) < 200, "its widths are to scale");
    int widths[6], fit;
    check(GetTextExtentExPointW(dc, word, 6, at20.cx / 2, &fit, widths, &part) && fit > 0 && fit < 6 && widths[fit - 1] <= at20.cx / 2 && part.cx == at20.cx, "GetTextExtentExPoint");

    DWORD size = GetFontUnicodeRanges(dc, 0);
    GLYPHSET *set = malloc(size);
    check(size && GetFontUnicodeRanges(dc, set) == size && set->cRanges && set->cGlyphsSupported >= 95, "GetFontUnicodeRanges");
    check(set->ranges[0].wcLow <= 32, "it starts with the space");
    free(set);

    WORD glyphs[6];
    check(GetGlyphIndicesW(dc, word, 6, glyphs, 0) == 6 && glyphs[1] != glyphs[4], "GetGlyphIndices");
    SIZE by_glyph;
    check(GetTextExtentPointI(dc, glyphs, 6, &by_glyph) && abs((int)by_glyph.cx - (int)at20.cx) <= 6, "GetTextExtentPointI");
    int advance[6];
    GOFFSET none[6] = {{0, 0}};
    SCRIPT_CACHE cache = 0;
    SCRIPT_ANALYSIS analysis = {0};
    check(GetCharWidthI(dc, 0, 6, glyphs, advance), "GetCharWidthI");
    advance[0] = 60; // the second letter goes there
    check(ScriptTextOut(dc, &cache, 20, 20, 0, 0, &analysis, 0, 0, glyphs, 2, advance, 0, none) == S_OK, "ScriptTextOut");
    GdiFlush();
    check(inked(dc, 18, 15, 50, 60) > 20 && !inked(dc, 50, 15, 78, 60) && inked(dc, 78, 15, 100, 60) > 10, "it goes by the advances");
    ScriptFreeCache(&cache);

    HMODULE embedding = LoadLibraryW(L"t2embed.dll");
    Embed embed = (Embed)(void *)GetProcAddress(embedding, "TTEmbedFont");
    EmbeddingType rights_of = (EmbeddingType)(void *)GetProcAddress(embedding, "TTGetEmbeddingType");
    ULONG rights = 99, status = 0;
    check(embed && rights_of && !rights_of(dc, &rights) && rights >= 1 && rights <= 4, "TTGetEmbeddingType");
    Store whole = {0}, some = {0};
    static const USHORT letters[] = {'A', 'B', 'C'};
    check(!embed(dc, 0, 1, &rights, &status, save, &whole, 0, 0, 0, 0), "TTEmbedFont");
    check(!embed(dc, 1, 1, &rights, &status, save, &some, letters, 3, 0, 0), "TTEmbedFont with three letters");
    check(whole.size > 1000 && *(ULONG *)whole.data == whole.size && *(USHORT *)(whole.data + 34) == 0x504c, "header of the embedded font");
    check(some.size > 500 && some.size < whole.size, "a subset is smaller");
    free(whole.data), free(some.data);
    SelectObject(dc, before);
    DeleteObject(small), DeleteObject(large);
}

int main(void) {
    // Text needs the window system.
    HWND window = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 0, 0, 10, 10, 0, 0, 0, 0);
    HDC dc = CreateCompatibleDC(0);
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 200, -200, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    void *pixels = 0;
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &pixels, 0, 0);
    HGDIOBJ old = SelectObject(dc, bitmap);
    RECT all = {0, 0, 200, 200};
    check(window && pixels && FillRect(dc, &all, GetStockObject(WHITE_BRUSH)), "a bitmap to draw on");
    HBITMAP plain = CreateDIBSection(dc, &info, DIB_RGB_COLORS, 0, 0, 0);
    check(plain != 0, "CreateDIBSection without a place for the address");
    DeleteObject(plain);
    drawing(dc);
    text(dc);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    DestroyWindow(window);
    printf("gdi drawing: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
