// SPDX-License-Identifier: MIT
// PE32+: tab stops, keys by ANSI character, CreateIcon. Exit 0: all right.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned char B;
typedef unsigned long long P;
#define API __declspec(dllimport)
API void ExitProcess(U);
API P CreateCompatibleDC(P);
API P CreateCompatibleBitmap(P, int, int);
API P SelectObject(P, P);
API U GetPixel(P, int, int);
API int PatBlt(P, int, int, int, int, U);
API P GetDC(P);
API int GetTextExtentPoint32W(P, const W *, int, int *);
API int GetTextMetricsW(P, void *);
API int TabbedTextOutW(P, int, int, const W *, int, int, const int *, int);
API int TabbedTextOutA(P, int, int, const char *, int, int, const int *, int);
API U GetTabbedTextExtentW(P, const W *, int, int, const int *);
API U GetTabbedTextExtentA(P, const char *, int, int, const int *);
API short VkKeyScanA(char);
API short VkKeyScanW(W);
API P CreateIcon(P, int, int, B, B, const B *, const B *);
API int GetIconInfo(P, void *);
API int DestroyIcon(P);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

// Columns with ink in a part of the picture.
static int ink(P dc, int left, int right) {
    int n = 0;
    for (int x = left; x < right; ++x)
        for (int y = 0; y < 30; ++y) if (GetPixel(dc, x, y) != 0xffffff) { ++n; break; }
    return n;
}

void start(void) {
    P screen = GetDC(0), dc = CreateCompatibleDC(screen);
    CHECK(1, dc && SelectObject(dc, CreateCompatibleBitmap(screen, 400, 30)) && PatBlt(dc, 0, 0, 400, 30, 0xff0062));
    int a[2], b[2], metrics[20], every = 100, stops[2] = {50, 120}, right = -200;
    CHECK(2, GetTextExtentPoint32W(dc, L"ab", 2, a) && GetTextExtentPoint32W(dc, L"xyz", 3, b) && GetTextMetricsW(dc, metrics));
    // No tab, the default, one distance, several stops.
    CHECK(3, GetTabbedTextExtentW(dc, L"ab", 2, 0, 0) == ((U)a[0] | (U)a[1] << 16));
    CHECK(4, (GetTabbedTextExtentW(dc, L"ab\txyz", 6, 0, 0) & 0xffff) == (U)(8 * metrics[5] + b[0]));
    CHECK(5, (GetTabbedTextExtentW(dc, L"ab\t\txyz", 7, 1, &every) & 0xffff) == (U)(200 + b[0]));
    CHECK(6, (GetTabbedTextExtentA(dc, "ab\tab\txyz", 9, 2, stops) & 0xffff) == (U)(120 + b[0]));
    CHECK(7, (GetTabbedTextExtentW(dc, L"ab\t", 3, 1, &every) & 0xffff) == 100);
    // Drawn at the stops, and before a right edge.
    CHECK(8, (TabbedTextOutW(dc, 0, 2, L"ab\txyz", 6, 1, &every, 0) & 0xffff) == 100 + b[0]);
    CHECK(9, ink(dc, 0, a[0]) && !ink(dc, a[0] + 2, 98) && ink(dc, 100, 100 + b[0]) && !ink(dc, 102 + b[0], 400));
    PatBlt(dc, 0, 0, 400, 30, 0xff0062);
    CHECK(10, (TabbedTextOutA(dc, 0, 2, "\txyz", 4, 1, &right, 0) & 0xffff) == 200);
    CHECK(11, !ink(dc, 0, 197 - b[0]) && ink(dc, 200 - b[0], 200) && !ink(dc, 203, 400));
    CHECK(12, !TabbedTextOutW(dc, 0, 0, 0, 3, 0, 0, 0) && !GetTabbedTextExtentW(dc, L"a", 1, 1, 0));
    CHECK(13, VkKeyScanA('A') == VkKeyScanW(L'A') && (VkKeyScanA('a') & 0xff) == 'A' && VkKeyScanA('A') >> 8 == 1);
    static const B masks[32] = {0}, colors[32] = {0xff, 0xff};
    struct { int icon; U x, y; P mask, color; } info;
    P icon = CreateIcon(0, 16, 16, 1, 1, masks, colors);
    CHECK(14, icon && GetIconInfo(icon, &info) && info.icon && info.mask && info.color && DestroyIcon(icon));
    CHECK(15, !CreateIcon(0, 0, 16, 1, 1, masks, colors) && !CreateIcon(0, 16, 16, 1, 1, 0, colors));
    ExitProcess(0);
}
