// SPDX-License-Identifier: MIT
// Fonts far above the size of any screen text. Programs measure with them so
// that advances do not get rounded, and draw with them through a mapping mode.
typedef unsigned short WCHAR;
typedef unsigned long DWORD;
typedef void *HANDLE;
typedef HANDLE HDC, HFONT, HGDIOBJ, HWND, HBITMAP;
typedef struct { int left, top, right, bottom; } RECT;
typedef struct { int cx, cy; } SIZE;
typedef struct { int abcA; unsigned abcB; int abcC; } ABC;
typedef struct { unsigned gmBlackBoxX, gmBlackBoxY; int x, y; short gmCellIncX, gmCellIncY; } GLYPHMETRICS;
typedef struct { int tmHeight, tmAscent, tmDescent, tmInternalLeading, rest[7]; unsigned char tail[16]; } TEXTMETRICW;
typedef struct { DWORD size; int width, height; unsigned short planes, bits; DWORD other[7]; } BITMAPINFO;
_Static_assert(sizeof(TEXTMETRICW) == 60 && sizeof(GLYPHMETRICS) == 20 && sizeof(BITMAPINFO) == 44, "ABI");
#define API __declspec(dllimport)
API HDC CreateCompatibleDC(HDC);
API HFONT CreateFontW(int, int, int, int, int, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, const WCHAR *);
API HGDIOBJ SelectObject(HDC, HGDIOBJ), GetStockObject(int);
API HBITMAP CreateDIBSection(HDC, const void *, unsigned, void **, HANDLE, DWORD);
API int GetCharWidth32W(HDC, unsigned, unsigned, int *), GetCharABCWidthsW(HDC, unsigned, unsigned, ABC *);
API int GetTextExtentPoint32W(HDC, const WCHAR *, int, SIZE *), GetTextMetricsW(HDC, TEXTMETRICW *);
API DWORD GetGlyphOutlineW(HDC, unsigned, unsigned, GLYPHMETRICS *, DWORD, void *, const void *);
API DWORD SetTextColor(HDC, DWORD);
API int SetBkMode(HDC, int), SetMapMode(HDC, int), DeleteObject(HGDIOBJ), GdiFlush(void);
API int TextOutW(HDC, int, int, const WCHAR *, int);
API int SetWindowExtEx(HDC, int, int, SIZE *), SetViewportExtEx(HDC, int, int, SIZE *);
API int FillRect(HDC, const RECT *, HANDLE), DestroyWindow(HWND);
API HWND CreateWindowExW(DWORD, const WCHAR *, const WCHAR *, DWORD, int, int, int, int, HWND, HANDLE, HANDLE, void *);
API _Noreturn void ExitProcess(unsigned);
#define NULL ((void *)0)
enum { WHITE_BRUSH, TRANSPARENT = 1, MM_TEXT = 1, MM_ANISOTROPIC = 8 };
#define WS_POPUP 0x80000000ul
#define GDI_ERROR 0xfffffffful

static HFONT font(int height) {
    return CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Inter");
}
static int near_to(int a, int b, int slack) { return a >= b - slack && a <= b + slack; }
static int ink(const DWORD *bits, int width, RECT r) {
    int n = 0;
    for (int y = r.top; y < r.bottom; ++y)
        for (int x = r.left; x < r.right; ++x)
            n += (bits[y * width + x] & 0xffffff) != 0xffffff;
    return n;
}

void mainCRTStartup(void) {
    HDC dc = CreateCompatibleDC(NULL);
    HFONT em = font(-2048), twice = font(-4096), big = font(-300);
    if (!dc || !em || !twice || !big) ExitProcess(1);
    HGDIOBJ old = SelectObject(dc, em);
    if (!old) ExitProcess(2);
    static const WCHAR text[] = L"Folie";
    int width[5], sum = 0;
    ABC abc;
    SIZE size;
    for (int i = 0; i < 5; ++i) {
        if (!GetCharWidth32W(dc, text[i], text[i], width + i) || width[i] < 200) ExitProcess(3);
        if (!GetCharABCWidthsW(dc, text[i], text[i], &abc) || abc.abcA + (int)abc.abcB + abc.abcC != width[i]) ExitProcess(4);
        sum += width[i];
    }
    if (!GetTextExtentPoint32W(dc, text, 5, &size) || size.cx != sum || size.cy < 2048) ExitProcess(5);
    TEXTMETRICW metrics;
    if (!GetTextMetricsW(dc, &metrics) || metrics.tmHeight < 2048) ExitProcess(6);
    GLYPHMETRICS glyph;
    static const int same[4] = {65536, 0, 0, 65536};
    if (GetGlyphOutlineW(dc, 'F', 0, &glyph, 0, NULL, &same) == GDI_ERROR) ExitProcess(7);
    if (glyph.gmCellIncX != width[0] || glyph.gmBlackBoxY < 1200 || glyph.gmBlackBoxY > 1700) ExitProcess(8);
    SelectObject(dc, twice);
    for (int i = 0, w; i < 5; ++i)
        if (!GetCharWidth32W(dc, text[i], text[i], &w) || !near_to(w, 2 * width[i], 1)) ExitProcess(9);

    // 32 pixels per em have the same proportions.
    HWND window = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 0, 0, 40, 40, NULL, NULL, NULL, NULL);
    if (!window) ExitProcess(22);
    HFONT small = font(-32);
    SelectObject(dc, small);
    if (!GetTextExtentPoint32W(dc, text, 5, &size) || !near_to(size.cx, sum / 64, 4)) ExitProcess(10);

    BITMAPINFO info = {.size = 40, .width = 400, .height = -400, .planes = 1, .bits = 32};
    DWORD *bits;
    HBITMAP bitmap = CreateDIBSection(dc, &info, 0, (void **)&bits, NULL, 0);
    if (!bitmap || !SelectObject(dc, bitmap)) ExitProcess(11);
    RECT all = {0, 0, 400, 400};
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, 0);
    // A caller which sizes its cache from TEXTMETRIC must keep the entire
    // descender. Check a 9 pt UI font at both 96 and 144 DPI.
    for (int pixels = 12; pixels <= 18; pixels += 6) {
        HFONT ui = font(-pixels);
        if (!ui || !SelectObject(dc, ui) || !GetTextMetricsW(dc, &metrics) ||
            !GetTextExtentPoint32W(dc, L"gpy", 3, &size) || size.cy != metrics.tmHeight ||
            metrics.tmAscent + metrics.tmDescent != size.cy ||
            size.cy - metrics.tmInternalLeading != pixels) ExitProcess(18);
        FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
        if (!TextOutW(dc, 0, 0, L"gpy", 3)) ExitProcess(19);
        GdiFlush();
        if (!ink(bits, 400, (RECT){0, metrics.tmAscent, size.cx, size.cy}) ||
            ink(bits, 400, (RECT){0, size.cy, size.cx, 50})) ExitProcess(20);
        // The outline origin is measured up from the same baseline as TextOut.
        if (GetGlyphOutlineW(dc, 'g', 0, &glyph, 0, NULL, &same) == GDI_ERROR ||
            !glyph.gmBlackBoxY) ExitProcess(23);
        FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
        if (!TextOutW(dc, 0, 0, L"g", 1)) ExitProcess(24);
        GdiFlush();
        int top = 0;
        while (top < size.cy && !ink(bits, 400, (RECT){0, top, size.cx, top + 1})) ++top;
        if (top == size.cy || top + glyph.y != metrics.tmAscent) ExitProcess(25);
        SelectObject(dc, small);
        if (!DeleteObject(ui)) ExitProcess(21);
    }
    // A stem of H is black from the cap height to the baseline, the middle is open.
    SelectObject(dc, big);
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
    if (!TextOutW(dc, 0, 0, L"H", 1)) ExitProcess(12);
    GdiFlush();
    int count = ink(bits, 400, all);
    if (count < 8000 || count > 30000) ExitProcess(13);
    RECT above = {0, 0, 400, 40}, below = {0, 310, 400, 400};
    if (ink(bits, 400, above) || ink(bits, 400, below)) ExitProcess(14);

    // The same large font through a mapping mode covers screen sized cells.
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 2048, 2048, NULL);
    SetViewportExtEx(dc, 32, 32, NULL);
    SelectObject(dc, em);
    FillRect(dc, &(RECT){0, 0, 400 * 64, 400 * 64}, GetStockObject(WHITE_BRUSH));
    if (!TextOutW(dc, 0, 0, L"H", 1)) ExitProcess(15);
    GdiFlush();
    RECT cell = {0, 0, 40, 40};
    count = ink(bits, 400, all);
    if (count < 60 || count > 500 || ink(bits, 400, cell) != count) ExitProcess(16);
    SetMapMode(dc, MM_TEXT);
    SelectObject(dc, old);
    if (window) DestroyWindow(window);
    if (!DeleteObject(em) || !DeleteObject(twice) || !DeleteObject(big) || !DeleteObject(small)) ExitProcess(17);
    ExitProcess(0);
}
