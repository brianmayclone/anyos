// SPDX-License-Identifier: MIT
// Calls that media players and terminals make at their start: the old chain of
// clipboard viewers, cursors of two colors, font families, amounts of money,
// ANSI names of regions and files. Exit code 0, or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { H hwnd; U message; H w, l; U time; int x, y; } Message;
typedef struct { int icon; U x, y; H mask, color; } IconInfo;
typedef struct { U digits, zero, grouping; const wchar_t *decimal, *thousand; U negative, positive; const wchar_t *symbol; } Currency;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetModuleHandleW(const wchar_t *);
API(U) GetLastError(void);
API(void) Sleep(U);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(U) RegisterClassW(const void *);
API(H) DefWindowProcW(H, U, H, H);
API(int) DestroyWindow(H);
API(int) PeekMessageW(Message *, H, U, U, U);
API(H) DispatchMessageW(const Message *);
API(H) SetClipboardViewer(H);
API(H) GetClipboardViewer(void);
API(int) ChangeClipboardChain(H, H);
API(int) OpenClipboard(H);
API(int) EmptyClipboard(void);
API(int) CloseClipboard(void);
API(H) SetClipboardData(U, H);
API(H) GlobalAlloc(U, H);
API(void *) GlobalLock(H);
API(int) GlobalUnlock(H);
API(H) CreateCursor(H, int, int, int, int, const void *, const void *);
API(H) CreateIconIndirect(const IconInfo *);
API(int) GetIconInfo(H, IconInfo *);
API(int) DestroyCursor(H);
API(H) SetCursor(H);
API(H) CreateBitmap(int, int, U, U, const void *);
API(int) DeleteObject(H);
API(H) CreateCompatibleDC(H);
API(int) DeleteDC(H);
API(int) EnumFontFamiliesW(H, const wchar_t *, void *, H);
API(int) EnumFontFamiliesA(H, const char *, void *, H);
API(int) EnumFontFamiliesExA(H, const void *, void *, H, U);
API(int) EnumSystemLocalesA(void *, U);
API(int) IsValidLanguageGroup(U, U);
API(int) GetCurrencyFormatW(U, U, const wchar_t *, const Currency *, wchar_t *, int);
API(U) GetLongPathNameA(const char *, char *, U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int drawn[2], changed[2], families, english;
static H window[2];
static H __stdcall proc(H h, U m, H w, H l) {
    const int i = h == window[1];
    if (m == 0x308) ++drawn[i];
    if (m == 0x30d) ++changed[i];
    return DefWindowProcW(h, m, w, l);
}
static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void copy_something(void) {
    const H memory = GlobalAlloc(2, 8);
    wchar_t *text = GlobalLock(memory);
    text[0] = 'h', text[1] = 'i', text[2] = 0;
    GlobalUnlock(memory);
    CHECK(OpenClipboard(window[0]) && EmptyClipboard() && SetClipboardData(13, memory) && CloseClipboard());
}
static void pump(void) {
    Message m;
    for (int i = 0; i < 30; ++i, Sleep(10)) while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static int __stdcall wide_family(const int *font, const int *metrics, U type, H data) {
    ++families;
    return data == 7 && type == 4 && metrics[0] > 0 && ((const wchar_t *)font)[14] ? 5 : 0; // the name follows 28 bytes
}
static int __stdcall narrow_family(const char *font, const int *metrics, U type, H data) {
    ++families;
    return data == 8 && type == 4 && metrics[0] > 0 && font[28] > ' ' && font[29] > ' ' ? 6 : 0;
}
static int __stdcall region(const char *id) {
    english |= id[0] == '0' && id[4] == '0' && id[5] == '4' && id[6] == '0' && id[7] == '9' && !id[8];
    return 1;
}
void mainCRTStartup(void) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = L"Viewer"};
    CHECK(RegisterClassW(&kind));
    for (int i = 0; i < 2; ++i) CHECK((window[i] = CreateWindowExW(0, kind.name, L"Viewer", 0xcf0000, 0, 0, 200, 100, 0, 0, kind.module, 0)));
    CHECK(!GetClipboardViewer());
    CHECK(!SetClipboardViewer(window[0]) && !GetLastError() && drawn[0] == 1 && GetClipboardViewer() == window[0]);
    CHECK(SetClipboardViewer(window[1]) == window[0] && drawn[1] == 1 && GetClipboardViewer() == window[1]);
    copy_something(), pump();
    CHECK(drawn[1] == 2 && drawn[0] == 1); // handing on is up to the program
    ChangeClipboardChain(window[0], 0);
    CHECK(changed[1] == 1);
    CHECK(ChangeClipboardChain(window[1], window[0]) && GetClipboardViewer() == window[0]);
    copy_something(), pump();
    CHECK(drawn[0] == 2 && drawn[1] == 2);
    CHECK(ChangeClipboardChain(window[0], 0) && !GetClipboardViewer());
    CHECK(!SetClipboardViewer(3) && GetLastError() == 1400);
    CHECK(DestroyWindow(window[0]) && DestroyWindow(window[1]));

    // The empty cursor that hides the pointer above a video.
    static const unsigned char clear[128] = {[0 ... 127] = 0xff}, none[128];
    H cursor = CreateCursor(kind.module, 1, 2, 32, 32, clear, none);
    IconInfo info;
    CHECK(cursor && GetIconInfo(cursor, &info) && !info.icon && info.x == 1 && info.y == 2);
    DeleteObject(info.mask), DeleteObject(info.color);
    SetCursor(cursor), SetCursor(0);
    CHECK(DestroyCursor(cursor));
    // One bitmap of two colors with the picture below its mask.
    static const unsigned char both[256] = {[0 ... 127] = 0xff};
    const H mask = CreateBitmap(32, 64, 1, 1, both);
    info = (IconInfo){.x = 31, .y = 31, .mask = mask};
    CHECK(mask && (cursor = CreateIconIndirect(&info)) && DestroyCursor(cursor) && DeleteObject(mask));

    const H dc = CreateCompatibleDC(0);
    CHECK(EnumFontFamiliesW(dc, 0, wide_family, 7) == 5 && families);
    CHECK(EnumFontFamiliesA(dc, 0, narrow_family, 8) == 6);
    static const unsigned char any[60] = {[23] = 1};
    CHECK(EnumFontFamiliesExA(dc, any, narrow_family, 8, 0) == 6 && DeleteDC(dc));

    CHECK(EnumSystemLocalesA(region, 1) && english);
    CHECK(IsValidLanguageGroup(1, 1) && !IsValidLanguageGroup(99, 1) && !IsValidLanguageGroup(1, 9));
    wchar_t text[40];
    Currency c = {2, 1, 3, L",", L".", 8, 3, L"EUR"};
    CHECK(GetCurrencyFormatW(0x409, 0, L"-1234567.891", &c, text, 40) == 18 && same(text, L"-1.234.567,89 EUR"));
    CHECK(GetCurrencyFormatW(0x409, 0, L"0.5", &c, text, 40) && same(text, L"0,50 EUR"));
    c.negative = 0;
    CHECK(GetCurrencyFormatW(0x409, 0, L"-3", &c, text, 40) && same(text, L"(EUR3,00)"));
    CHECK(GetCurrencyFormatW(0x409, 0, L"-0.001", &c, text, 40) && same(text, L"0,00 EUR"));
    CHECK(!GetCurrencyFormatW(0x409, 0, L"12", &c, text, 3) && GetLastError() == 122);
    CHECK(GetCurrencyFormatW(0x409, 0, L"1234.5", 0, text, 40) && same(text, L"$1,234.50"));
    char path[80];
    CHECK(GetLongPathNameA("C:\\Windows", path, 80) == 10 && path[3] == 'W' && GetLongPathNameA("C:\\Windows", path, 4) == 11);
    CHECK(!GetLongPathNameA("C:\\not there", path, 80) && GetLastError() == 2);
    ExitProcess(0);
}
