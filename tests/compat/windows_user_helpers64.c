// SPDX-License-Identifier: MIT
// PE32+ helpers of USER32, GDI32, SHLWAPI and SHELL32 that applications
// load on demand. Exit code 0 is success, otherwise the failing line.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { int l, t, r, b; } Rect;
typedef struct { int x, y; } Point;
typedef struct { U size, mask, type, state, id; H submenu, checked, unchecked, data; W *text; U length; H bitmap; } Item;
_Static_assert(sizeof(Item) == 80, "MENUITEMINFOW");
#define API __declspec(dllimport)
API _Noreturn void ExitProcess(U);
API U GetLastError(void);
API void *GlobalAlloc(U, size_t), *GlobalLock(void *), *LocalFree(void *);
API int GlobalUnlock(void *);
API H CreatePopupMenu(void), GetSubMenu(H, int), CreateRectRgn(int, int, int, int), GetDC(H), CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int), SelectObject(H, H), CreatePolygonRgn(const Point *, int, int);
API H CreateRoundRectRgn(int, int, int, int, int, int), CreateFontA(int, int, int, int, int, U, U, U, U, U, U, U, U, const char *);
API int DestroyMenu(H), GetMenuItemCount(H), InsertMenuItemW(H, U, int, const Item *), InsertMenuItemA(H, U, int, const Item *);
API int SetMenuItemInfoW(H, U, int, const Item *), GetMenuItemInfoW(H, U, int, Item *), GetMenuItemInfoA(H, U, int, Item *);
API int GetMenuStringA(H, U, char *, int, U), SetMenuDefaultItem(H, U, U);
API U GetMenuDefaultItem(H, U, U), GetMenuItemID(H, int);
API int DeleteObject(H), GetRgnBox(H, Rect *), PtInRegion(H, int, int), GetClipBox(H, Rect *), ExcludeClipRect(H, int, int, int, int);
API int InvertRgn(H, H), ScrollDC(H, int, int, const Rect *, const Rect *, H, Rect *), DeleteDC(H), PatBlt(H, int, int, int, int, U);
API int BitBlt(H, int, int, int, int, H, int, int, U), StretchBlt(H, int, int, int, int, H, int, int, int, int, U);
API H CreateSolidBrush(U);
API U GetPixel(H, int, int), SetPixel(H, int, int, U);
API U CharUpperBuffW(W *, U), CharLowerBuffW(W *, U), CharUpperBuffA(char *, U);
API int SubtractRect(Rect *, const Rect *, const Rect *), GetKeyNameTextW(int, W *, int), IsCharAlphaA(char), IsCharUpperA(char);
API int UnpackDDElParam(U, intptr_t, H *, H *), FreeDDElParam(U, intptr_t);
API int IsCharAlphaW(W), IsCharAlphaNumericW(W), IsCharUpperW(W), IsCharLowerW(W), IsCharLowerA(char), IsGUIThread(int);
API int GetKeyNameTextA(int, char *, int), GetKeyboardLayoutNameW(W *), GetKeyboardLayoutNameA(char *), GetLastInputInfo(U *);
API int CalculatePopupWindowPosition(const Point *, const Point *, U, const Rect *, Rect *);
API U MapVirtualKeyExW(U, U, H), MapVirtualKeyW(U, U), GetTickCount(void);
API H GetKeyboardLayout(U);
API intptr_t PackDDElParam(U, H, H);
API W *StrChrW(const W *, W), *StrStrW(const W *, const W *), *StrStrIW(const W *, const W *), *StrDupW(const W *);
API int StrToIntW(const W *), StrToIntExA(const char *, U, int *), PathIsFileSpecW(const W *), PathCompactPathExW(W *, const W *, U, U);
API W *PathRemoveBackslashW(W *);
API void PathRemoveBlanksW(W *);
API U UrlEscapeW(const W *, W *, U *, U), UrlGetPartW(const W *, W *, U *, U, U), UrlCanonicalizeW(const W *, W *, U *, U);
API U SHCreateThreadRef(int *, void **), SHSetThreadRef(void *), SHGetThreadRef(void **);
API U DragQueryFileW(void *, U, W *, U), DragQueryFileA(void *, U, char *, U);
API int DragQueryPoint(void *, Point *);
API void DragFinish(void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int same_a(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void copy(W *out, const W *in) { while ((*out++ = *in++)) {} }
static U release(void *o) { return ((U (*)(void *))(*(void ***)o)[2])(o); }

static void menus(void) {
    W text[32];
    char ansi[32];
    H menu = CreatePopupMenu(), sub = CreatePopupMenu();
    CHECK(menu && sub);
    Item item = {.size = sizeof item, .mask = 0x40 | 2 | 0x20 | 1, .state = 8, .id = 10, .data = 0x123456789abcull, .text = (W *)L"Zweite"};
    CHECK(InsertMenuItemW(menu, 0, 1, &item));
    item = (Item){.size = sizeof item, .mask = 0x40 | 2, .id = 9, .text = (W *)"Erste"};
    CHECK(InsertMenuItemA(menu, 10, 0, &item)); // before command 10
    item = (Item){.size = sizeof item, .mask = 0x100, .type = 0x800};
    CHECK(InsertMenuItemW(menu, ~0u, 1, &item));
    CHECK(GetMenuItemCount(menu) == 3 && GetMenuItemID(menu, 0) == 9 && GetMenuItemID(menu, 1) == 10);
    item = (Item){.size = sizeof item, .mask = 0x40 | 0x20 | 1, .text = text, .length = 32};
    CHECK(GetMenuItemInfoW(menu, 10, 0, &item));
    CHECK(same(text, L"Zweite") && item.length == 6 && item.data == 0x123456789abcull && (item.state & 8));
    // A state change keeps the label and data.
    item = (Item){.size = sizeof item, .mask = 1, .state = 3};
    CHECK(SetMenuItemInfoW(menu, 1, 1, &item));
    item = (Item){.size = sizeof item, .mask = 0x40 | 0x20 | 1, .text = (W *)ansi, .length = sizeof ansi};
    CHECK(GetMenuItemInfoA(menu, 10, 0, &item));
    CHECK(same_a(ansi, "Zweite") && item.data == 0x123456789abcull && (item.state & 11) == 3);
    CHECK(GetMenuStringA(menu, 9, ansi, 4, 0) == 3 && same_a(ansi, "Ers"));
    item = (Item){.size = sizeof item, .mask = 4, .submenu = sub};
    CHECK(SetMenuItemInfoW(menu, 9, 0, &item) && GetSubMenu(menu, 0) == sub);
    item.submenu = menu; // a menu cannot contain itself
    CHECK(!SetMenuItemInfoW(menu, 10, 0, &item));
    CHECK(GetMenuDefaultItem(menu, 0, 0) == ~0u);
    CHECK(SetMenuDefaultItem(menu, 10, 0));
    CHECK(GetMenuDefaultItem(menu, 0, 0) == ~0u && GetMenuDefaultItem(menu, 0, 1) == 10 && GetMenuDefaultItem(menu, 1, 1) == 1);
    CHECK(!SetMenuDefaultItem(menu, 77, 0) && SetMenuDefaultItem(menu, ~0u, 0) && GetMenuDefaultItem(menu, 0, 1) == ~0u);
    item = (Item){.size = 12, .mask = 1};
    CHECK(!SetMenuItemInfoW(menu, 10, 0, &item) && GetLastError() == 87);
    CHECK(DestroyMenu(menu));
}

static void drawing(void) {
    Rect r;
    Point triangle[] = {{0, 0}, {20, 0}, {0, 20}};
    H rgn = CreatePolygonRgn(triangle, 3, 1);
    CHECK(rgn && GetRgnBox(rgn, &r) == 3 && r.l == 0 && r.t == 0 && r.r == 20 && r.b == 20);
    CHECK(PtInRegion(rgn, 2, 2) && !PtInRegion(rgn, 15, 15));
    DeleteObject(rgn);
    Point box[] = {{2, 3}, {12, 3}, {12, 9}, {2, 9}};
    rgn = CreatePolygonRgn(box, 4, 2);
    CHECK(rgn && GetRgnBox(rgn, &r) == 2 && r.l == 2 && r.t == 3 && r.r == 12 && r.b == 9);
    DeleteObject(rgn);
    rgn = CreateRoundRectRgn(0, 0, 41, 41, 20, 20);
    CHECK(rgn && GetRgnBox(rgn, &r) == 3 && r.r == 40 && r.b == 40);
    CHECK(!PtInRegion(rgn, 0, 0) && PtInRegion(rgn, 20, 0) && PtInRegion(rgn, 0, 20) && !PtInRegion(rgn, 39, 39));
    DeleteObject(rgn);

    H screen = GetDC(0), dc = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, 32, 32);
    CHECK(dc && bitmap && SelectObject(dc, bitmap));
    CHECK(PatBlt(dc, 0, 0, 32, 32, 0xff0062)); // WHITENESS
    CHECK(SetPixel(dc, 4, 4, 0xff) != ~0u);
    H exposed = CreateRectRgn(0, 0, 0, 0);
    CHECK(ScrollDC(dc, 3, 5, NULL, NULL, exposed, &r));
    CHECK(GetPixel(dc, 7, 9) == 0xff && r.l == 0 && r.t == 0 && r.r == 32 && r.b == 32);
    CHECK(PtInRegion(exposed, 1, 20) && PtInRegion(exposed, 20, 2) && !PtInRegion(exposed, 10, 10));
    rgn = CreateRectRgn(20, 20, 24, 24);
    CHECK(InvertRgn(dc, rgn) && GetPixel(dc, 21, 21) == 0 && GetPixel(dc, 24, 24) == 0xffffff);
    CHECK(ExcludeClipRect(dc, 0, 0, 32, 10) == 2 && GetClipBox(dc, &r) == 2 && r.t == 10 && r.b == 32);
    CHECK(ExcludeClipRect(dc, 28, 0, 40, 40) == 2 && GetClipBox(dc, &r) == 2 && r.l == 0 && r.r == 28);
    CHECK(ExcludeClipRect(dc, 0, 0, 40, 40) == 1);
    // Raster operations on a fresh target, including mirrored extents.
    H other = CreateCompatibleDC(screen), pixels = CreateCompatibleBitmap(screen, 8, 8), brush = CreateSolidBrush(0x0000ff);
    CHECK(other && pixels && brush && SelectObject(other, pixels));
    CHECK(PatBlt(other, 0, 0, 8, 8, 0x42) && GetPixel(other, 3, 3) == 0); // BLACKNESS
    SelectObject(other, brush);
    CHECK(PatBlt(other, 8, 8, -4, -4, 0xf00021)); // PATCOPY over 4..8
    CHECK(GetPixel(other, 3, 3) == 0 && GetPixel(other, 4, 4) == 0xff && GetPixel(other, 7, 7) == 0xff);
    CHECK(PatBlt(other, 0, 0, 8, 8, 0x5a0049)); // PATINVERT
    CHECK(GetPixel(other, 3, 3) == 0xff && GetPixel(other, 4, 4) == 0);
    CHECK(PatBlt(other, 0, 0, 1, 1, 0x550009) && GetPixel(other, 0, 0) == 0xffff00); // DSTINVERT
    CHECK(!PatBlt(other, 0, 0, 1, 1, 0xcc0020)); // SRCCOPY has no source here
    H third = CreateCompatibleDC(screen), more = CreateCompatibleBitmap(screen, 8, 8);
    CHECK(SelectObject(third, more) && PatBlt(third, 0, 0, 8, 8, 0xff0062));
    CHECK(BitBlt(third, 0, 0, 8, 8, other, 0, 0, 0x8800c6)); // SRCAND
    CHECK(GetPixel(third, 0, 0) == 0xffff00 && GetPixel(third, 3, 3) == 0xff && GetPixel(third, 5, 5) == 0);
    CHECK(BitBlt(third, 0, 0, 8, 8, other, 0, 0, 0xee0086) && GetPixel(third, 3, 3) == 0xff); // SRCPAINT
    CHECK(BitBlt(third, 0, 0, 8, 8, other, 0, 0, 0x660046) && GetPixel(third, 3, 3) == 0); // SRCINVERT
    CHECK(StretchBlt(third, 7, 0, -8, 8, other, 0, 0, 8, 8, 0xcc0020)); // mirrored copy
    CHECK(GetPixel(third, 6, 0) == 0xffff00 && GetPixel(third, 0, 7) == 0);
    DeleteDC(other), DeleteDC(third), DeleteObject(pixels), DeleteObject(more), DeleteObject(brush);
    H font = CreateFontA(-16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Segoe UI");
    CHECK(font);
    DeleteObject(font), DeleteObject(rgn), DeleteObject(exposed), DeleteDC(dc), DeleteObject(bitmap);
}

static void strings(void) {
    W text[64];
    char ansi[] = "abc1";
    int n;
    copy(text, L"aBc\x00e4!");
    CHECK(CharUpperBuffW(text, 5) == 5 && same(text, L"ABC\x00c4!"));
    CHECK(CharLowerBuffW(text, 2) == 2 && same(text, L"abC\x00c4!"));
    CHECK(CharUpperBuffA(ansi, 2) == 2 && same_a(ansi, "ABc1"));
    CHECK(IsCharAlphaA('q') && !IsCharAlphaA('1') && IsCharUpperA('Q') && !IsCharUpperA('q'));
    CHECK(GetKeyNameTextW(0x3b << 16, text, 64) == 2 && same(text, L"F1"));
    CHECK(GetKeyNameTextW(0x44 << 16, text, 64) == 3 && same(text, L"F10"));
    CHECK(GetKeyNameTextW(0x153 << 16, text, 4) == 3 && same(text, L"Del"));
    Rect a = {0, 0, 10, 10}, left = {0, -1, 4, 11}, hole = {2, 2, 4, 4}, r;
    CHECK(SubtractRect(&r, &a, &left) && r.l == 4 && r.t == 0 && r.r == 10 && r.b == 10);
    CHECK(SubtractRect(&r, &a, &hole) && r.l == 0 && r.r == 10 && !SubtractRect(&r, &a, &a));
    H low, high;
    intptr_t packed = PackDDElParam(0x3e5, 0x11112222, 0x33334444);
    CHECK(packed && UnpackDDElParam(0x3e5, packed, &low, &high) && low == 0x11112222 && high == 0x33334444);
    CHECK(FreeDDElParam(0x3e5, packed));

    const W *phrase = L"Datei Bearbeiten";
    CHECK(StrChrW(phrase, 'B') == phrase + 6 && !StrChrW(phrase, 'z'));
    CHECK(StrStrW(phrase, L"arb") == phrase + 8 && !StrStrW(phrase, L"ARB") && StrStrIW(phrase, L"ARB") == phrase + 8);
    W *dup = StrDupW(phrase);
    CHECK(dup && dup != phrase && same(dup, phrase) && !LocalFree(dup));
    CHECK(StrToIntW(L"-42x") == -42 && StrToIntW(L"x") == 0);
    CHECK(StrToIntExA(" 0x1F", 1, &n) && n == 31 && StrToIntExA("-7", 0, &n) && n == -7 && !StrToIntExA("q", 0, &n));
    copy(text, L"C:\\Daten\\"); PathRemoveBackslashW(text); CHECK(same(text, L"C:\\Daten"));
    copy(text, L"C:\\"); PathRemoveBackslashW(text); CHECK(same(text, L"C:\\"));
    copy(text, L"  a b  "); PathRemoveBlanksW(text); CHECK(same(text, L"a b"));
    CHECK(PathIsFileSpecW(L"brief.docx") && !PathIsFileSpecW(L"C:brief.docx"));
    CHECK(PathCompactPathExW(text, L"C:\\Benutzer\\Test\\brief.docx", 20, 0) && same(text, L"C:\\Be...\\brief.docx"));
}

static void urls(void) {
    W out[128];
    U n = 128;
    CHECK(!UrlEscapeW(L"http://a/b c", out, &n, 0) && same(out, L"http://a/b%20c") && n == 14);
    n = 128;
    CHECK(!UrlEscapeW(L"\x00e4", out, &n, 0x40000) && same(out, L"%C3%A4"));
    n = 4;
    CHECK(UrlEscapeW(L"http://a/b c", out, &n, 0) == 0x80004003u && n == 15);
    const W *url = L"https://user:pw@Host.example:81/x/y?q=1#f";
    n = 128; CHECK(!UrlGetPartW(url, out, &n, 1, 0) && same(out, L"https"));
    n = 128; CHECK(!UrlGetPartW(url, out, &n, 2, 0) && same(out, L"Host.example") && n == 12);
    n = 128; CHECK(!UrlGetPartW(url, out, &n, 3, 0) && same(out, L"user"));
    n = 128; CHECK(!UrlGetPartW(url, out, &n, 5, 0) && same(out, L"81"));
    n = 128; CHECK(!UrlGetPartW(url, out, &n, 6, 0) && same(out, L"q=1"));
    n = 128; CHECK(UrlGetPartW(L"http://a/", out, &n, 5, 0) == 1);
    n = 128; CHECK(!UrlCanonicalizeW(L"HTTP://Host/a/./b/../c?X", out, &n, 0) && same(out, L"http://host/a/c?X"));
    n = 128; CHECK(!UrlCanonicalizeW(L"http://host", out, &n, 0) && same(out, L"http://host/"));
}

static void shell(void) {
    int count = 0;
    void *ref, *again;
    CHECK(!SHCreateThreadRef(&count, &ref) && count == 1 && !SHSetThreadRef(ref));
    CHECK(!SHGetThreadRef(&again) && again == ref && count == 2 && release(again) == 1);
    CHECK(!SHSetThreadRef(NULL) && SHGetThreadRef(&again) == 0x80004002u && !release(ref) && !count);
    static const W names[] = L"C:\\a.docx\0C:\\bc.xlsx\0";
    void *drop = GlobalAlloc(0x42, 20 + sizeof names);
    CHECK(drop);
    U *head = GlobalLock(drop);
    CHECK(head);
    head[0] = 20, head[1] = 5, head[2] = 6, head[4] = 1;
    for (U i = 0; i < sizeof names / 2; ++i) ((W *)(head + 5))[i] = names[i];
    GlobalUnlock(drop);
    W out[32];
    char ansi[32];
    Point p;
    CHECK(DragQueryFileW(drop, ~0u, NULL, 0) == 2 && DragQueryFileW(drop, 1, NULL, 0) == 10);
    CHECK(DragQueryFileW(drop, 1, out, 32) == 10 && same(out, L"C:\\bc.xlsx"));
    CHECK(DragQueryFileA(drop, 0, ansi, 32) == 9 && same_a(ansi, "C:\\a.docx") && !DragQueryFileW(drop, 2, out, 32));
    CHECK(DragQueryPoint(drop, &p) && p.x == 5 && p.y == 6);
    DragFinish(drop);
}

static void input(void) {
    W name[9];
    char ansi[16];
    U info[2] = {8, 0}, layout = 0;
    CHECK(!IsGUIThread(0) && IsGUIThread(1) && IsGUIThread(0));
    CHECK(IsCharAlphaW(0xe4) && !IsCharAlphaW('1') && IsCharAlphaNumericW('1') && !IsCharAlphaNumericW('-'));
    CHECK(IsCharUpperW(0xc4) && !IsCharUpperW(0xe4) && IsCharLowerW(0xe4) && IsCharLowerA('a') && !IsCharLowerA('A'));
    CHECK(GetKeyboardLayoutNameW(name) && !name[8] && GetKeyboardLayoutNameA(ansi) && !ansi[8]);
    for (int i = 0; i < 8; ++i) {
        CHECK(ansi[i] == (char)name[i]);
        layout = layout << 4 | (U)(name[i] <= '9' ? name[i] - '0' : name[i] - 'A' + 10);
    }
    CHECK(layout == (GetKeyboardLayout(0) & 0xffff));
    CHECK(GetKeyNameTextA(0x000f0000, ansi, 16) == 3 && same_a(ansi, "Tab"));
    CHECK(GetKeyNameTextA(0x000f0000, ansi, 3) == 2 && same_a(ansi, "Ta"));
    CHECK(MapVirtualKeyExW('A', 0, GetKeyboardLayout(0)) == MapVirtualKeyW('A', 0));
    CHECK(GetLastInputInfo(info) && GetTickCount() - info[1] < 600000);
    info[0] = 4;
    CHECK(!GetLastInputInfo(info) && GetLastError() == 87);
}
static void popups(void) {
    Point at = {100, 100}, size = {50, 40}, corner = {-5000, -5000};
    Rect r, none = {90, 90, 200, 120};
    CHECK(CalculatePopupWindowPosition(&at, &size, 0, NULL, &r) && r.l == 100 && r.t == 100 && r.r == 150 && r.b == 140);
    CHECK(CalculatePopupWindowPosition(&at, &size, 0x28, NULL, &r) && r.l == 50 && r.t == 60);
    CHECK(CalculatePopupWindowPosition(&at, &size, 0x14, NULL, &r) && r.l == 75 && r.t == 80);
    CHECK(CalculatePopupWindowPosition(&at, &size, 0x40, &none, &r) && r.l == 100 && r.t == 120);
    CHECK(CalculatePopupWindowPosition(&at, &size, 0, &none, &r) && r.l == 200 && r.t == 100);
    CHECK(CalculatePopupWindowPosition(&corner, &size, 0, NULL, &r) && r.l == 0 && r.t == 0);
    CHECK(!CalculatePopupWindowPosition(NULL, &size, 0, NULL, &r) && GetLastError() == 87);
}

void start(void) {
    input();
    popups();
    menus();
    drawing();
    strings();
    urls();
    shell();
    ExitProcess(0);
}
