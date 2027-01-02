// SPDX-License-Identifier: MIT
// WM_ERASEBKGND: when BeginPaint sends it, what the default does and how a
// dialog chooses its brush.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned u32;
typedef unsigned short u16;
#define IMPORT __declspec(dllimport)
#define C __stdcall
typedef struct { u32 size, style; void *proc; int class_extra, window_extra; H instance, icon, cursor, background; const u16 *menu, *name; H small; } Class;
typedef struct { H dc; int erase; int rect[4]; int rest[2]; unsigned char reserved[32]; } Paint;
IMPORT void C ExitProcess(u32);
IMPORT void C Sleep(u32);
IMPORT H C GetModuleHandleW(const u16 *);
IMPORT u16 C RegisterClassExW(const Class *);
IMPORT H C CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, H, H, H, void *);
IMPORT H C CreateDialogIndirectParamW(H, const void *, H, void *, H);
IMPORT H C DefWindowProcW(H, u32, H, H);
IMPORT H C SendMessageW(H, u32, H, H);
IMPORT int C UpdateWindow(H);
IMPORT int C PeekMessageW(void *, H, u32, u32, u32);
IMPORT H C DispatchMessageW(const void *);
IMPORT int C GetUpdateRect(H, int *, int);
IMPORT int C InvalidateRect(H, const int *, int);
IMPORT H C BeginPaint(H, Paint *);
IMPORT int C EndPaint(H, const Paint *);
IMPORT H C GetDC(H);
IMPORT int C ReleaseDC(H, H);
IMPORT int C DestroyWindow(H);
IMPORT int C SaveDC(H);
IMPORT int C RestoreDC(H, int);
IMPORT int C FillRect(H, const int *, H);
IMPORT int C FrameRect(H, const int *, H);
IMPORT int C DrawFocusRect(H, const int *);
IMPORT int C InvertRect(H, const int *);
IMPORT int C PatBlt(H, int, int, int, int, u32);
IMPORT int C BitBlt(H, int, int, int, int, H, int, int, u32);
IMPORT int C StretchBlt(H, int, int, int, int, H, int, int, int, int, u32);
IMPORT H C CreateCompatibleDC(H);
IMPORT H C CreateDIBSection(H, const void *, u32, u32 **, H, u32);
IMPORT int C DeleteDC(H);
IMPORT int C StretchDIBits(H, int, int, int, int, int, int, int, int, const void *, const void *, u32, u32);
IMPORT int C AlphaBlend(H, int, int, int, int, H, int, int, int, int, u32);
IMPORT u32 C GetPixel(H, int, int);
IMPORT u32 C SetPixel(H, int, int, u32);
IMPORT int C SetPixelV(H, int, int, u32);
IMPORT H C CreateSolidBrush(u32);
IMPORT H C CreatePen(int, int, u32);
IMPORT int C Rectangle(H, int, int, int, int);
IMPORT int C Polygon(H, const int (*)[2], int);
IMPORT int C Polyline(H, const int (*)[2], int);
#ifndef _WIN64
IMPORT int C ExtFloodFill(H, int, int, u32, u32);
#endif
IMPORT int C IntersectClipRect(H, int, int, int, int);
IMPORT int C ExcludeClipRect(H, int, int, int, int);
IMPORT int C PtVisible(H, int, int);
IMPORT int C RectVisible(H, const int *);
IMPORT H C SelectObject(H, H);
IMPORT int C DeleteObject(H);
IMPORT int C MoveToEx(H, int, int, int *);
IMPORT int C LineTo(H, int, int);
IMPORT int C GetCurrentPositionEx(H, int *);
IMPORT int C SetBkMode(H, int);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

static H red, green, blue;
static int own, erased, painted, flag, dialog_asked;
static const int partial[4] = {3, 5, 11, 13};
static const int points[][2] = {{3, 5}, {10, 5}, {10, 12}, {3, 12}};
static H C procedure(H h, u32 m, H w, H l) {
    if (m == 0x14) {
        ++erased;
        if (own == 1) return 0; // leaves the background to WM_PAINT
        if (own == 2) {
            static const int all[4] = {0, 0, 1000, 1000};
            FillRect(w, all, blue);
            return 1;
        }
    }
    if (m == 0x0f && own != 3) {
        Paint p;
        CHECK(1, BeginPaint(h, &p));
        flag = p.erase;
        ++painted;
        if (own == 4) { // draws more than it was asked for
            static const int all[4] = {0, 0, 1000, 1000};
#ifdef _M_IX86
            for (int i = 0; i < 4; ++i) CHECK(27, p.rect[i] == partial[i]);
#endif
            SaveDC(p.dc);
            RestoreDC(p.dc, -1);
            FillRect(p.dc, all, blue);
        }
        if (own == 5) CHECK(45, PatBlt(p.dc, 0, 0, 100, 100, 0x550009)); // DSTINVERT
        const u32 copy = 0xcc0020; // SRCCOPY
        if (own == 6) CHECK(52, BitBlt(p.dc, 0, 0, 16, 16, p.dc, 32, 32, copy));
        if (own == 7) CHECK(53, StretchBlt(p.dc, 0, 0, 16, 16, p.dc, 32, 32, 8, 8, copy));
        if (own == 8) CHECK(61, BitBlt(p.dc, 3, 5, 8, 8, p.dc, 0, 5, copy));
        if (own == 9) CHECK(62, StretchBlt(p.dc, 3, 5, 8, 8, p.dc, 1, 5, 4, 8, copy));
        if (own == 10) CHECK(70, BitBlt(p.dc, 5, 3, 8, 8, p.dc, 5, 0, copy));
        if (own == 11) CHECK(71, StretchBlt(p.dc, 5, 3, 8, 8, p.dc, 5, 1, 8, 4, copy));
        if (own == 12) CHECK(81, AlphaBlend(p.dc, 0, 0, 16, 16, p.dc, 32, 32, 8, 8, 128u << 16));
        if (own == 13 || own == 14) {
            int n = own == 13 ? 16 : 8;
            // Top-down 32-bit BI_RGB. DIB pixels use BGR bytes, unlike COLORREF.
            const u32 info[10] = {40, (u32)n, (u32)-n, 1 | (32u << 16)};
            u32 bits[16 * 16];
            for (int i = 0; i < n * n; ++i)
                bits[i] = i % n < n / 2 ? 0x00ff0000 : 0x000000ff;
            CHECK(87, StretchDIBits(p.dc, 0, 0, 16, 16, 0, 0, n, n, bits, info, 0, copy) == n);
        }
        if (own == 15) {
            // Bottom-up 24-bit BI_RGB. Seven BGR triples and three padding bytes per row.
            static const u32 info[10] = {40, 7, 8, 1 | (24u << 16)};
            unsigned char bits[8][24];
            for (int row = 0; row < 8; ++row) {
                for (int col = 0; col < 7; ++col) {
                    bits[row][3 * col] = 0x40 + col;
                    bits[row][3 * col + 1] = 0x20 + row;
                    bits[row][3 * col + 2] = 0x10;
                }
                bits[row][21] = bits[row][22] = bits[row][23] = 0xee;
            }
            CHECK(94, StretchDIBits(p.dc, 0, 0, 14, 16, 0, 0, 7, 8, bits, info, 0, copy) == 8);
        }
        if (own == 16) {
            CHECK(100, SetPixel(p.dc, 5, 8, 0x123456) == 0x123456 &&
                       SetPixel(p.dc, 8, 8, 0xabcdef) == 0xabcdef);
            CHECK(101, SetPixelV(p.dc, 5, 9, 0xabcdef) && SetPixelV(p.dc, 8, 9, 0x123456));
            SetPixel(p.dc, 6, 8, 0x123456);
            SetPixelV(p.dc, 7, 9, 0xabcdef);
        }
        if (own == 17) CHECK(107, FrameRect(p.dc, partial, blue));
        if (own == 18) {
            H pen = CreatePen(2, 1, 0xff0000); // PS_DOT
            int pos[2];
            CHECK(113, pen && SaveDC(p.dc) && SelectObject(p.dc, pen) && SetBkMode(p.dc, 1));
            CHECK(114, MoveToEx(p.dc, 1, 8, 0) && LineTo(p.dc, 13, 8));
            CHECK(115, GetCurrentPositionEx(p.dc, pos) && pos[0] == 13 && pos[1] == 8);
            CHECK(116, RestoreDC(p.dc, -1) && DeleteObject(pen));
        }
        if (own == 19) CHECK(123, DrawFocusRect(p.dc, partial));
        if (own == 20) CHECK(128, InvertRect(p.dc, partial));
        if (own == 21) {
            H pen = CreatePen(0, 1, 0xff0000);
            CHECK(133, pen && SaveDC(p.dc) && SelectObject(p.dc, pen) && SelectObject(p.dc, red));
            CHECK(134, Rectangle(p.dc, 3, 5, 11, 13));
            CHECK(135, RestoreDC(p.dc, -1) && DeleteObject(pen));
        }
        if (own == 22 || own == 23) {
            H pen = CreatePen(0, 1, 0xff0000);
            CHECK(141, pen && SaveDC(p.dc) && SelectObject(p.dc, pen) && SelectObject(p.dc, red));
            CHECK(142, own == 22 ? Polygon(p.dc, points, 4) : Polyline(p.dc, points, 4));
            CHECK(143, RestoreDC(p.dc, -1) && DeleteObject(pen));
        }
#ifndef _WIN64
        if (own >= 24 && own <= 27) {
            int surface = own & 1, gap = own >= 26;
            CHECK(152, SaveDC(p.dc) && SelectObject(p.dc, red));
            // Stop at blue in border mode or follow green in surface mode.
            int filled = ExtFloodFill(p.dc, gap ? 6 : 4, 8, surface ? 0x00ff00 : 0xff0000, surface);
            CHECK(153 + gap, !!filled == !gap);
            CHECK(155, RestoreDC(p.dc, -1));
        }
#endif
        if (own == 28) {
            CHECK(182, !PtVisible(p.dc, 6, 8) && !PtVisible(p.dc, 7, 8));
            CHECK(183, PtVisible(p.dc, 5, 8) && PtVisible(p.dc, 8, 8));
            CHECK(184, !RectVisible(p.dc, (const int[4]){6, 5, 8, 13}));
            CHECK(185, RectVisible(p.dc, (const int[4]){6, 5, 9, 13}));
        }
        EndPaint(h, &p);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
#ifdef _M_IX86
IMPORT H C SetWindowLongW(H, int, H);
IMPORT H C CallWindowProcW(H, H, u32, H, H);
static H previous;
static H C subclass(H h, u32 m, H w, H l) {
    if (m == 0x136 && w && l == h) return blue;
    return CallWindowProcW(previous, h, m, w, l);
}
#endif
static H C dialog(H h, u32 m, H w, H l) {
    if (m == 0x136 && w && l == h) return ++dialog_asked, green;
    return 0;
}
static u32 pixel(H h, int x, int y) {
    H dc = GetDC(h);
    u32 color = GetPixel(dc, x, y);
    ReleaseDC(h, dc);
    return color;
}
static void repaint(H h, const int *rect, int erase) {
    erased = painted = 0;
    InvalidateRect(h, rect, erase);
    UpdateWindow(h);
}

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    red = CreateSolidBrush(0x0000ff), green = CreateSolidBrush(0x00ff00), blue = CreateSolidBrush(0xff0000);
    Class c = {.size = sizeof c, .proc = procedure, .instance = instance, .background = red, .name = L"WxeErase"};
    CHECK(2, sizeof c == (sizeof(H) == 8 ? 80 : 48) && sizeof(Paint) == (sizeof(H) == 8 ? 72 : 64) && RegisterClassExW(&c));
    H top = CreateWindowExW(0, c.name, L"Erase", 0x10cf0000, 50, 50, 300, 200, 0, 0, instance, 0);
    CHECK(3, top);
    // Consume the host's initial full repaint before testing partial updates.
    // UpdateWindow alone can run before the first native WM_PAINT is polled.
    H message[8];
    int initial = 0;
    for (int i = 0; i < 200 && !initial; ++i) {
        initial = PeekMessageW(message, top, 15, 15, 1);
        if (!initial) Sleep(5);
    }
    CHECK(38, initial);
    DispatchMessageW(message);
    CHECK(4, painted);
    CHECK(15, erased);
    CHECK(5, pixel(top, 20, 20) == 0x0000ff && !flag);
    // Content outside the erased area and without erase stays.
    static const int some[4] = {0, 0, 10, 10}, corner[4] = {0, 0, 5, 5};
    H dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 100, 100}, green);
    ReleaseDC(top, dc);
    repaint(top, 0, 0);
    CHECK(6, painted == 1 && !erased && pixel(top, 2, 2) == 0x00ff00);
    repaint(top, corner, 1);
    CHECK(7, painted == 1 && erased == 1);
    CHECK(8, pixel(top, 2, 2) == 0x0000ff && pixel(top, 50, 50) == 0x00ff00);
    own = 2;
    repaint(top, some, 1);
    CHECK(9, erased == 1 && !flag && pixel(top, 8, 8) == 0xff0000 && pixel(top, 50, 50) == 0x00ff00);
    own = 1;
    repaint(top, 0, 1);
    CHECK(10, erased == 1 && flag && pixel(top, 50, 50) == 0x00ff00);
    // DefWindowProc paints the background and completes the paint.
    own = 3;
    repaint(top, 0, 1);
    CHECK(11, erased == 1 && pixel(top, 50, 50) == 0x0000ff);
    // What WM_PAINT draws outside the invalid area is not shown, later drawing is.
    own = 4;
    repaint(top, partial, 0);
    CHECK(16, painted == 1 && pixel(top, 8, 8) == 0xff0000 &&
              pixel(top, 2, 2) == 0x0000ff && pixel(top, 50, 50) == 0x0000ff);
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 100, 100}, green);
    ReleaseDC(top, dc);
    CHECK(17, pixel(top, 50, 50) == 0x00ff00);
    // A second invalidation extends an already queued WM_PAINT. Removing
    // the message leaves its bounds available until BeginPaint.
    static const int left[4] = {3, 5, 7, 13}, right[4] = {7, 5, 11, 13};
    int bounds[4];
    painted = 0;
    CHECK(28, InvalidateRect(top, left, 0));
    // A filtered peek can stage an earlier activation or size event first.
    // Leave those events in the queue and peek without removing WM_PAINT.
    int queued = 0;
    for (int i = 0; i < 32 && !queued; ++i)
        queued = PeekMessageW(message, top, 15, 15, 0);
    CHECK(36, queued);
    CHECK(29, GetUpdateRect(top, bounds, 0));
    for (int i = 0; i < 4; ++i) CHECK(30, bounds[i] == left[i]);
    CHECK(31, InvalidateRect(top, right, 0));
    CHECK(37, PeekMessageW(message, top, 15, 15, 1));
    CHECK(32, GetUpdateRect(top, bounds, 0));
    for (int i = 0; i < 4; ++i) CHECK(33, bounds[i] == partial[i]);
    DispatchMessageW(message);
    CHECK(34, painted == 1 && !GetUpdateRect(top, bounds, 0) && !PeekMessageW(message, top, 15, 15, 1));
    CHECK(35, pixel(top, 4, 8) == 0xff0000 && pixel(top, 9, 8) == 0xff0000 &&
              pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    // Same rcPaint bounds, but neither erase nor paint may fill the gap.
    static const int first[4] = {3, 5, 6, 13}, second[4] = {8, 5, 11, 13};
    for (int erase = 0; erase <= 1; ++erase) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 100, 100}, green);
        ReleaseDC(top, dc);
        painted = erased = 0;
        CHECK(39, InvalidateRect(top, first, erase) && InvalidateRect(top, second, erase));
        UpdateWindow(top);
        CHECK(40, painted == 1 && erased == erase);
        CHECK(41, pixel(top, 4, 8) == 0xff0000 && pixel(top, 9, 8) == 0xff0000);
        CHECK(42 + erase, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
        CHECK(44, pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    }
    // A non-idempotent operation must invert the overlap only once.
    static const int a[4] = {3, 5, 9, 13}, b[4] = {5, 5, 11, 13};
    own = 5;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 100, 100}, green);
    ReleaseDC(top, dc);
    CHECK(46, InvalidateRect(top, a, 0) && InvalidateRect(top, b, 0));
    UpdateWindow(top);
    CHECK(47, pixel(top, 4, 8) == 0xff00ff && pixel(top, 7, 8) == 0xff00ff &&
              pixel(top, 10, 8) == 0xff00ff && pixel(top, 11, 8) == 0x00ff00);
    // DSTINVERT must preserve both pixels between disjoint update rectangles.
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 100, 100}, green);
    ReleaseDC(top, dc);
    CHECK(48, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(49, pixel(top, 4, 8) == 0xff00ff && pixel(top, 9, 8) == 0xff00ff);
    CHECK(50, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
    CHECK(51, pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    // Clip only the destination. Both spans must retain their source offsets.
    for (int stretch = 0; stretch <= 1; ++stretch) {
        own = 6 + stretch;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        FillRect(dc, (const int[4]){32, 32, 48, 48}, blue);
        FillRect(dc, (const int[4]){32, 32, stretch ? 35 : 38, 48}, red);
        ReleaseDC(top, dc);
        CHECK(54, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        CHECK(55 + stretch, pixel(top, 4, 8) == 0x0000ff && pixel(top, 9, 8) == 0xff0000);
        CHECK(57 + stretch, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
        CHECK(59 + stretch, pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);

        // Moving right, x=8 reads the original red at x=5 (scaled: x=3).
        // Copying each span separately from left to right would read blue.
        own = 8 + stretch;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        FillRect(dc, (const int[4]){0, 5, 3, 13}, blue);
        FillRect(dc, first, red);
        ReleaseDC(top, dc);
        CHECK(63, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        CHECK(64 + stretch, pixel(top, 3, 8) == 0xff0000 && pixel(top, 5, 8) == 0xff0000);
        CHECK(66 + stretch, pixel(top, 8, 8) == 0x0000ff);
        CHECK(68 + stretch, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);

        // Moving down, row 8 needs the original row 5 (scaled: row 3).
        // A top-to-bottom copy would already have overwritten it with blue.
        static const int upper[4] = {5, 3, 13, 6}, lower[4] = {5, 8, 13, 11};
        own = 10 + stretch;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        FillRect(dc, (const int[4]){5, 0, 13, 3}, blue);
        FillRect(dc, upper, red);
        ReleaseDC(top, dc);
        CHECK(72, InvalidateRect(top, upper, 0) && InvalidateRect(top, lower, 0));
        UpdateWindow(top);
        CHECK(73 + stretch, pixel(top, 8, 3) == 0xff0000 && pixel(top, 8, 5) == 0xff0000);
        CHECK(75 + stretch, pixel(top, 8, 8) == 0x0000ff);
        CHECK(77 + stretch, pixel(top, 8, 6) == 0x00ff00 && pixel(top, 8, 7) == 0x00ff00);
        CHECK(79 + stretch, pixel(top, 8, 2) == 0xff0000 && pixel(top, 8, 11) == 0x00ff00);
    }
    // Scale red and blue over green. An overlap must receive only one blend.
    own = 12;
    for (int overlap = 0; overlap <= 1; ++overlap) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        FillRect(dc, (const int[4]){32, 32, 36, 40}, red);
        FillRect(dc, (const int[4]){36, 32, 40, 40}, blue);
        ReleaseDC(top, dc);
        CHECK(82, InvalidateRect(top, overlap ? a : first, 0) && InvalidateRect(top, overlap ? b : second, 0));
        UpdateWindow(top);
        CHECK(83, pixel(top, 4, 8) == 0x007f80 && pixel(top, 9, 8) == 0x807f00);
        if (overlap) {
            CHECK(85, pixel(top, 7, 8) == 0x007f80 && pixel(top, 8, 8) == 0x807f00);
        } else {
            CHECK(84, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
        }
        CHECK(86, pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    }
    // Both direct and scaled DIB transfers must preserve the untouched columns.
    for (int stretch = 0; stretch <= 1; ++stretch) {
        own = 13 + stretch;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        ReleaseDC(top, dc);
        CHECK(88, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        CHECK(89, pixel(top, 4, 8) == 0x0000ff && pixel(top, 9, 8) == 0xff0000);
        CHECK(90 + stretch, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
        CHECK(92 + stretch, pixel(top, 2, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    }
    // At 2x scale, destination rows 5 and 12 read stored rows 5 and 1.
    own = 15;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    CHECK(95, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(96, pixel(top, 4, 5) == 0x422510 && pixel(top, 9, 5) == 0x442510);
    CHECK(97, pixel(top, 4, 12) == 0x422110 && pixel(top, 9, 12) == 0x442110);
    CHECK(98, pixel(top, 6, 5) == 0x00ff00 && pixel(top, 7, 12) == 0x00ff00);
    CHECK(99, pixel(top, 4, 4) == 0x00ff00 && pixel(top, 9, 13) == 0x00ff00);
    // Both pixel APIs may draw at the edges but must leave the gap untouched.
    own = 16;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    CHECK(102, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(103, pixel(top, 5, 8) == 0x123456 && pixel(top, 8, 8) == 0xabcdef);
    CHECK(104, pixel(top, 5, 9) == 0xabcdef && pixel(top, 8, 9) == 0x123456);
    CHECK(105, pixel(top, 6, 8) == 0x00ff00);
    CHECK(106, pixel(top, 7, 9) == 0x00ff00);
    // Clip one frame, without creating new vertical edges along the gap.
    own = 17;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    CHECK(108, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(109, pixel(top, 3, 8) == 0xff0000 && pixel(top, 10, 8) == 0xff0000);
    for (int y = 5; y <= 12; y += 7) {
        CHECK(110, pixel(top, 4, y) == 0xff0000 && pixel(top, 9, y) == 0xff0000);
        CHECK(111, pixel(top, 6, y) == 0x00ff00 && pixel(top, 7, y) == 0x00ff00);
    }
    CHECK(112, pixel(top, 5, 8) == 0x00ff00 && pixel(top, 8, 8) == 0x00ff00);
    // Dots start at x=1. Clipping must skip x=7 without restarting at x=8.
    own = 18;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    CHECK(117, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(118, pixel(top, 3, 8) == 0xff0000 && pixel(top, 5, 8) == 0xff0000);
    CHECK(119, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
    CHECK(120, pixel(top, 8, 8) == 0x00ff00 && pixel(top, 9, 8) == 0xff0000 &&
               pixel(top, 10, 8) == 0x00ff00);
    CHECK(121, pixel(top, 1, 8) == 0x00ff00 && pixel(top, 11, 8) == 0x00ff00);
    // Keep the checkerboard phase across the gap. A second XOR removes the frame.
    own = 19;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    for (int remove = 0; remove <= 1; ++remove) {
        CHECK(124, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        dc = GetDC(top);
        CHECK(122, GetPixel(dc, 7, 5) == 0x00ff00 && GetPixel(dc, 6, 12) == 0x00ff00);
        for (int y = 5; y < 13; ++y) {
            for (int x = 3; x < 11; ++x) {
                int edge = y == 5 || y == 12 || x == 3 || x == 10;
                int dot = edge && (x < 6 || x >= 8) && !((x + y) & 1);
                CHECK(125 + remove, GetPixel(dc, x, y) == (!remove && dot ? 0xff00ffu : 0x00ff00u));
            }
        }
        ReleaseDC(top, dc);
    }
    // Invert the restored green area twice, leaving the two gap columns intact.
    own = 20;
    for (int restore = 0; restore <= 1; ++restore) {
        CHECK(129, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        CHECK(127, pixel(top, 6, 8) == 0x00ff00 && pixel(top, 7, 8) == 0x00ff00);
        u32 expected = restore ? 0x00ff00 : 0xff00ff;
        CHECK(130 + restore, pixel(top, 4, 8) == expected && pixel(top, 9, 8) == expected);
    }
    // Clip the blue outline and red fill without outlining the gap itself.
    own = 21;
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    ReleaseDC(top, dc);
    CHECK(136, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    dc = GetDC(top);
    for (int y = 5; y < 13; ++y)
        CHECK(132, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
    for (int y = 5; y < 13; ++y) {
        CHECK(137, GetPixel(dc, 3, y) == 0xff0000 && GetPixel(dc, 10, y) == 0xff0000);
        u32 expected = y == 5 || y == 12 ? 0xff0000 : 0x0000ff;
        CHECK(138, GetPixel(dc, 4, y) == expected && GetPixel(dc, 9, y) == expected);
        CHECK(139, GetPixel(dc, 5, y) == expected && GetPixel(dc, 8, y) == expected);
    }
    ReleaseDC(top, dc);
    // The same points make a filled polygon or an open, unfilled line.
    for (int open = 0; open <= 1; ++open) {
        own = 22 + open;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        ReleaseDC(top, dc);
        CHECK(144, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        dc = GetDC(top);
        for (int y = 5; y < 13; ++y)
            CHECK(140, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
        for (int y = 5; y < 13; ++y) {
            int edge = y == 5 || y == 12;
            u32 expected = edge ? 0xff0000 : open ? 0x00ff00 : 0x0000ff;
            CHECK(145 + open, GetPixel(dc, 5, y) == expected && GetPixel(dc, 8, y) == expected);
            CHECK(147 + open, GetPixel(dc, 10, y) == 0xff0000);
            if (!edge) CHECK(149 + open, GetPixel(dc, 3, y) == (open ? 0x00ff00u : 0xff0000u));
        }
        ReleaseDC(top, dc);
    }
#ifndef _WIN64
    // The gap blocks traversal even when both rectangles have the same color.
    for (own = 24; own <= 27; ++own) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        ReleaseDC(top, dc);
        CHECK(156, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
        UpdateWindow(top);
        dc = GetDC(top);
        for (int y = 5; y < 13; ++y)
            CHECK(151, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
        for (int y = 5; y < 13; ++y) {
            for (int x = 3; x < 6; ++x) CHECK(157, GetPixel(dc, x, y) == (own < 26 ? 0x0000ffu : 0x00ff00u));
            for (int x = 8; x < 11; ++x) CHECK(158, GetPixel(dc, x, y) == 0x00ff00);
        }
        ReleaseDC(top, dc);
    }
    // Outside WM_PAINT, a hole allows a detour but a full-height cut blocks it.
    for (int test = 0; test < 3; ++test) {
        int barrier = test == 0, inside = test == 2;
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        CHECK(160, SaveDC(dc) && SelectObject(dc, red));
        CHECK(161, IntersectClipRect(dc, 3, 5, 11, 13) == 2);
        CHECK(162, ExcludeClipRect(dc, 6, barrier ? 5 : 6, 8, barrier ? 13 : 12) == 3);
        int filled = ExtFloodFill(dc, inside ? 6 : 4, 8, 0x00ff00, 1);
        CHECK(163, RestoreDC(dc, -1));
        CHECK(159, GetPixel(dc, 6, 8) == 0x00ff00 && GetPixel(dc, 7, 8) == 0x00ff00);
        CHECK(164, !!filled == !inside);
        CHECK(165, GetPixel(dc, 4, 8) == (inside ? 0x00ff00u : 0x0000ffu));
        u32 far = barrier || inside ? 0x00ff00 : 0x0000ff;
        CHECK(166, GetPixel(dc, 9, 8) == far && GetPixel(dc, 6, 5) == far && GetPixel(dc, 7, 12) == far);
        CHECK(167, GetPixel(dc, 2, 8) == 0x00ff00 && GetPixel(dc, 4, 13) == 0x00ff00);
        ReleaseDC(top, dc);
    }
#endif
    // Excluded pixels are inaccessible until RestoreDC. Right and bottom are exclusive.
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    CHECK(169, SaveDC(dc) && IntersectClipRect(dc, 3, 5, 11, 13) == 2);
    CHECK(170, ExcludeClipRect(dc, 6, 6, 8, 12) == 3);
    CHECK(176, !PtVisible(dc, 6, 6) && !PtVisible(dc, 7, 11));
    CHECK(177, !RectVisible(dc, (const int[4]){6, 6, 8, 12}));
    CHECK(178, RectVisible(dc, (const int[4]){6, 6, 9, 12}));
    CHECK(179, PtVisible(dc, 8, 8) && PtVisible(dc, 7, 12));
    CHECK(180, PtVisible(dc, 3, 5) && !PtVisible(dc, 11, 8) && !PtVisible(dc, 4, 13));
    u32 hidden = GetPixel(dc, 6, 6);
    u32 outside_clip = GetPixel(dc, 2, 8);
    u32 blocked = SetPixel(dc, 6, 6, 0x123456);
    int blocked_v = SetPixelV(dc, 7, 11, 0xabcdef);
    u32 right_color = SetPixel(dc, 8, 8, 0xabcdef);
    int bottom_ok = SetPixelV(dc, 7, 12, 0x123456);
    CHECK(171, RestoreDC(dc, -1));
    CHECK(168, GetPixel(dc, 6, 6) == 0x00ff00 && GetPixel(dc, 7, 11) == 0x00ff00);
    CHECK(172, hidden == UINT32_MAX && outside_clip == UINT32_MAX);
    CHECK(173, blocked == UINT32_MAX && !blocked_v);
    CHECK(174, right_color == 0xabcdef && bottom_ok);
    CHECK(175, GetPixel(dc, 8, 8) == 0xabcdef && GetPixel(dc, 7, 12) == 0x123456);
    ReleaseDC(top, dc);
    // Repeat the polygon's disjoint update with visibility queries inside BeginPaint.
    own = 28;
    painted = 0;
    CHECK(181, InvalidateRect(top, first, 0) && InvalidateRect(top, second, 0));
    UpdateWindow(top);
    CHECK(186, painted == 1);
    // An odd-width cut exposes a paused or restarted dot pattern.
    dc = GetDC(top);
    FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
    H dotted = CreatePen(2, 1, 0xff0000); // PS_DOT
    int end[2];
    CHECK(188, dotted && SaveDC(dc) && SelectObject(dc, dotted) && SetBkMode(dc, 1));
    CHECK(189, IntersectClipRect(dc, 3, 5, 11, 13) == 2 && ExcludeClipRect(dc, 5, 6, 8, 12) == 3);
    CHECK(190, MoveToEx(dc, 1, 8, 0) && LineTo(dc, 13, 8) && GetCurrentPositionEx(dc, end));
    CHECK(191, RestoreDC(dc, -1) && DeleteObject(dotted));
    CHECK(187, GetPixel(dc, 5, 8) == 0x00ff00 && GetPixel(dc, 6, 8) == 0x00ff00 && GetPixel(dc, 7, 8) == 0x00ff00);
    for (int x = 1; x <= 13; ++x) {
        int dot = x == 3 || x == 9;
        CHECK(192, GetPixel(dc, x, 8) == (dot ? 0xff0000u : 0x00ff00u));
    }
    CHECK(193, end[0] == 13 && end[1] == 8);
    ReleaseDC(top, dc);
    // The cut crosses the top and the interior, leaving the bottom stroke intact.
    for (int open = 0; open <= 1; ++open) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        H pen = CreatePen(0, 1, 0xff0000);
        CHECK(195, pen && SaveDC(dc) && SelectObject(dc, pen) && SelectObject(dc, red));
        CHECK(196, IntersectClipRect(dc, 2, 3, 12, 14) == 2 && ExcludeClipRect(dc, 6, 4, 8, 10) == 3);
        CHECK(197, open ? Polyline(dc, points, 4) : Polygon(dc, points, 4));
        CHECK(198, RestoreDC(dc, -1) && DeleteObject(pen));
        for (int y = 5; y < 10; ++y)
            CHECK(194, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
        for (int y = 5; y <= 12; ++y) {
            for (int x = 3; x <= 10; ++x) {
                if (y < 10 && (x == 6 || x == 7)) continue;
                int edge = y == 5 || x == 10 || (y == 12 && x > 3) || (!open && x == 3);
                u32 expected = edge ? 0xff0000 : open ? 0x00ff00 : 0x0000ff;
                CHECK(199 + open, GetPixel(dc, x, y) == expected);
            }
        }
        ReleaseDC(top, dc);
    }
    // Both XOR operations must respect the same cut and undo themselves.
    for (int invert = 0; invert <= 1; ++invert) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        for (int undo = 0; undo <= 1; ++undo) {
            CHECK(203, SaveDC(dc) && IntersectClipRect(dc, 2, 3, 12, 14) == 2);
            CHECK(204, ExcludeClipRect(dc, 6, 4, 8, 10) == 3);
            CHECK(205, invert ? InvertRect(dc, partial) : DrawFocusRect(dc, partial));
            CHECK(206, RestoreDC(dc, -1));
            for (int y = 5; y < 10; ++y)
                CHECK(201 + invert, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
            for (int y = 5; y < 13; ++y) {
                for (int x = 3; x < 11; ++x) {
                    if (y < 10 && (x == 6 || x == 7)) continue;
                    int edge = y == 5 || y == 12 || x == 3 || x == 10;
                    int flip = !undo && (invert || (edge && !((x + y) & 1)));
                    CHECK(207 + 2 * invert + undo, GetPixel(dc, x, y) == (flip ? 0xff00ffu : 0x00ff00u));
                }
            }
        }
        ReleaseDC(top, dc);
    }
    // The clipped frame keeps its original edges. Only FillRect paints the interior.
    for (int fill = 0; fill <= 1; ++fill) {
        dc = GetDC(top);
        FillRect(dc, (const int[4]){0, 0, 16, 16}, green);
        CHECK(213, SaveDC(dc) && IntersectClipRect(dc, 2, 3, 12, 14) == 2);
        CHECK(214, ExcludeClipRect(dc, 6, 4, 8, 10) == 3);
        CHECK(215, fill ? FillRect(dc, partial, blue) : FrameRect(dc, partial, blue));
        CHECK(216, RestoreDC(dc, -1));
        for (int y = 4; y < 10; ++y)
            CHECK(211 + fill, GetPixel(dc, 6, y) == 0x00ff00 && GetPixel(dc, 7, y) == 0x00ff00);
        for (int y = 4; y <= 13; ++y) {
            for (int x = 2; x <= 11; ++x) {
                if (y < 10 && (x == 6 || x == 7)) continue;
                int inside = x >= 3 && x < 11 && y >= 5 && y < 13;
                int edge = y == 5 || y == 12 || x == 3 || x == 10;
                CHECK(217 + fill, GetPixel(dc, x, y) == (inside && (fill || edge) ? 0xff0000u : 0x00ff00u));
            }
        }
        ReleaseDC(top, dc);
    }
    // Distinct shades expose a shifted source or a self-copy reading its own writes.
    // AlphaBlend uses a separate source row because its rectangles must not overlap.
    for (int op = 0; op < 6; ++op) {
        dc = GetDC(top);
        for (int x = 0; x < 16; ++x) {
            CHECK(223, SetPixelV(dc, x, 8, x * 0x101010u));
            if (op == 3) CHECK(224, SetPixelV(dc, x, 10, (15 - x) * 0x101010u));
        }
        CHECK(225, SaveDC(dc) && IntersectClipRect(dc, 2, 3, 12, 14) == 2);
        CHECK(226, ExcludeClipRect(dc, 6, 4, 8, 10) == 3);
        if (op < 2)
            CHECK(227, BitBlt(dc, 3, 8, 8, 1, dc, op ? 6 : 0, 8, 0xcc0020));
        else if (op == 2)
            CHECK(228, StretchBlt(dc, 3, 8, 8, 1, dc, 1, 8, 4, 1, 0xcc0020));
        else if (op == 3)
            CHECK(229, AlphaBlend(dc, 3, 8, 8, 1, dc, 0, 10, 4, 1, 128u << 16));
        else if (op == 4)
            CHECK(235, BitBlt(dc, 3, 8, 8, 1, dc, 0, 8, 0x660046));
        else {
            const u32 info[10] = {40, 8, (u32)-1, 1 | (32u << 16)};
            u32 bits[8];
            for (int i = 0; i < 8; ++i) bits[i] = (i + 1) * 0x101010u;
            CHECK(236, StretchDIBits(dc, 3, 8, 8, 1, 0, 0, 8, 1, bits, info, 0, 0xcc0020) == 1);
        }
        CHECK(230, RestoreDC(dc, -1));
        CHECK(op < 4 ? 219 + op : 233 + op, GetPixel(dc, 6, 8) == 0x606060 && GetPixel(dc, 7, 8) == 0x707070);
        for (int x = 0; x < 16; ++x) {
            int shade = x * 16;
            if (x >= 3 && x < 11 && x != 6 && x != 7) {
                int col = (x - 3) / 2;
                if (op < 2) shade = (op ? x + 3 : x - 3) * 16;
                else if (op == 2) shade = (1 + col) * 16;
                else if (op == 3) shade = ((15 - col) * 16 * 128 + shade * 127 + 127) / 255;
                else if (op == 4) shade ^= (x - 3) * 16;
                else shade = (x - 2) * 16;
            }
            CHECK(op < 4 ? 231 + op : 235 + op, GetPixel(dc, x, 8) == shade * 0x010101u);
        }
        ReleaseDC(top, dc);
    }
    // The DIB section supplies both the source bytes and the destination.
    for (int dir = 0; dir < 2; ++dir) {
        const u32 info[10] = {40, 16, (u32)-1, 1 | (32u << 16)};
        u32 *bits = 0;
        H mem = CreateCompatibleDC(0);
        H bmp = CreateDIBSection(mem, info, 0, &bits, 0, 0);
        CHECK(241, mem && bmp && bits);
        H old = SelectObject(mem, bmp);
        CHECK(242, old && ExcludeClipRect(mem, 6, 0, 8, 1) == 3);
        for (int x = 0; x < 16; ++x) bits[x] = x * 0x101010u;
        CHECK(243, StretchDIBits(mem, 3, 0, 8, 1, dir ? 6 : 0, 0, 8, 1, bits, info, 0, 0xcc0020) == 1);
        for (int x = 0; x < 16; ++x) {
            int from = x;
            if (x >= 3 && x < 11 && x != 6 && x != 7) from += dir ? 3 : -3;
            CHECK(244 + dir, (bits[x] & 0xffffff) == from * 0x101010u);
        }
        CHECK(246, SelectObject(mem, old) && DeleteObject(bmp) && DeleteDC(mem));
    }
    // A vertical self-copy must preserve source rows across the clipped spans.
    for (int mode = 0; mode < 8; ++mode) {
        int up = mode & 1, bottom = (mode & 2) != 0, scale = mode < 4 ? 1 : 2;
        int sw = 16 / scale, sh = 8 / scale;
        const u32 info[10] = {40, 16, bottom ? 12u : (u32)-12, 1 | (32u << 16)};
        u32 *bits = 0;
        H mem = CreateCompatibleDC(0);
        H bmp = CreateDIBSection(mem, info, 0, &bits, 0, 0);
        CHECK(251, mem && bmp && bits);
        H old = SelectObject(mem, bmp);
        CHECK(252, old && ExcludeClipRect(mem, 6, 4, 8, 8) == 3);
        for (int i = 0; i < 16 * 12; ++i) bits[i] = i * 0x010101u;
        // The source touches the top or bottom, with sy measured from the first stored row.
        int sy = up != bottom ? 12 - sh : 0;
        CHECK(scale == 1 ? 253 : 255, StretchDIBits(mem, 0, 2, 16, 8, 0, sy, sw, sh, bits, info, 0, 0xcc0020) == sh);
        for (int y = 0; y < 12; ++y) {
            for (int x = 0; x < 16; ++x) {
                int hole = x >= 6 && x < 8 && y >= 4 && y < 8;
                int from = y, col = x;
                if (!hole && y >= 2 && y < 10) {
                    from = (up ? 12 - sh : 0) + (y - 2) / scale;
                    col = x / scale;
                }
                int row = bottom ? 11 - y : y;
                if (bottom) from = 11 - from;
                CHECK(scale == 1 ? 247 + up + 2 * hole : 255,
                      (bits[row * 16 + x] & 0xffffff) == (from * 16 + col) * 0x010101u);
            }
        }
        CHECK(254, SelectObject(mem, old) && DeleteObject(bmp) && DeleteDC(mem));
    }
    // A modeless dialog with its own surface asks for its background brush.
    static const u16 popup[] = {0, 0x9000, 0, 0, 0, 0, 0, 60, 40, 0, 0, 0};
    own = 0;
    H sheet = CreateDialogIndirectParamW(instance, popup, 0, dialog, 0);
    CHECK(18, sheet);
    repaint(sheet, 0, 1);
    CHECK(19, dialog_asked);
    CHECK(20, pixel(sheet, 5, 5) == 0x00ff00);
#ifdef _M_IX86
    previous = SetWindowLongW(sheet, -4, (H)subclass);
    CHECK(21, previous);
    repaint(sheet, 0, 1);
    CHECK(22, pixel(sheet, 5, 5) == 0xff0000);
    // Hosted pages use dialog parents. The page must not stain the parent DC.
    static const u16 page[] = {0, 0x5000, 0, 0, 0, 0, 0, 30, 20, 0, 0, 0};
    dialog_asked = 0;
    H hosted = CreateDialogIndirectParamW(instance, page, sheet, dialog, 0);
    CHECK(23, hosted);
    repaint(hosted, 0, 1);
    CHECK(24, dialog_asked);
    CHECK(25, pixel(hosted, 5, 5) == 0x00ff00);
    CHECK(26, pixel(sheet, 5, 5) == 0xff0000);
#endif
    DestroyWindow(sheet);
    dialog_asked = 0;
#ifndef _M_IX86
    // An empty dialog as a child asks for its brush.
    static const u16 template[] = {0, 0x5000, 0, 0, 0, 0, 0, 60, 40, 0, 0, 0};
    own = 0;
    H child = CreateDialogIndirectParamW(instance, template, top, dialog, 0);
    CHECK(12, child);
    UpdateWindow(child);
    CHECK(13, dialog_asked);
    CHECK(14, pixel(child, 5, 5) == 0x00ff00);
#endif
    DestroyWindow(top);
    ExitProcess(0);
}
