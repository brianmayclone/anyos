// SPDX-License-Identifier: MIT
// Entries, program data and searches of a combo box, for both text widths.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef intptr_t L;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API H GetModuleHandleW(const void *);
API unsigned short RegisterClassExW(const void *);
API H CreateWindowExW(unsigned, const wchar_t *, const wchar_t *, unsigned, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API L DefWindowProcW(H, unsigned, H, L);
API L SendMessageW(H, unsigned, H, L);
API L SendMessageA(H, unsigned, H, L);
API int IsWindowUnicode(H);
API int GetWindowTextA(H, char *, int);
API long SetWindowLongA(H, int, long);
API L CallWindowProcA(void *, H, unsigned, H, L);
API L SendDlgItemMessageW(H, int, unsigned, H, L);

struct cls { unsigned size, style; void *proc; int cls_extra, wnd_extra; H instance, icon, cursor, brush;
             const wchar_t *menu, *name; H small_icon; };
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define W(m, w, l) SendMessageW(h, m, (H)(w), (L)(l))
#define A(m, w, l) SendMessageA(h, m, (H)(w), (L)(l))

static int same_w(const wchar_t *a, const wchar_t *b) { while (*a && *a == *b) a++, b++; return *a == *b; }
static int same_a(const char *a, const char *b) { while (*a && *a == *b) a++, b++; return *a == *b; }

static H box(H parent, H instance, int id, unsigned style) {
    return CreateWindowExW(0, L"COMBOBOX", L"", 0x50210000 | style, 10, 10 + id * 40, 200, 200, parent, id, instance, 0);
}

#ifdef _M_IX86
static void *before;
static int asked;
static L __stdcall ansi(H h, unsigned m, H w, L l) {
    asked += m == 0x0d;
    return CallWindowProcA(before, h, m, w, l);
}
#endif

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    struct cls c = {.size = sizeof c, .proc = DefWindowProcW, .instance = instance, .name = L"Combo"};
    CHECK(10, RegisterClassExW(&c));
    H parent = CreateWindowExW(0, L"Combo", L"Combo", 0x10c80000, 80, 80, 300, 200, 0, 0, instance, 0);
    CHECK(11, parent);
    H h = box(parent, instance, 1, 3); // CBS_DROPDOWNLIST
    CHECK(12, h);
    wchar_t text[64];
    char narrow[64];
    static const wchar_t data[] = L"1033";

    // Entries and their data.
    CHECK(1, W(0x147, 0, 0) == -1 && W(0x150, 0, 0) == -1 && W(0x151, 0, 5) == -1);
    CHECK(2, W(0x143, 0, L"English") == 0 && A(0x143, 0, "German") == 1 && W(0x143, 0, L"Greek") == 2);
    CHECK(3, W(0x150, 1, 0) == 0);
    CHECK(4, W(0x151, 1, data) != -1 && W(0x150, 1, 0) == (L)data && W(0x150, 0, 0) == 0);
    CHECK(5, SendDlgItemMessageW(parent, 1, 0x151, 0, 77) != -1 && SendDlgItemMessageW(parent, 1, 0x150, 0, 0) == 77);
    CHECK(6, W(0x150, 3, 0) == -1 && W(0x150, -1, 0) == -1);

    // Texts.
    CHECK(20, W(0x149, 1, 0) == 6 && W(0x148, 1, text) == 6 && same_w(text, L"German"));
    CHECK(21, A(0x149, 0, 0) == 7 && A(0x148, 0, narrow) == 7 && same_a(narrow, "English"));
    CHECK(22, W(0x149, 9, 0) == -1 && W(0x148, 9, text) == -1);

    // Searches wrap around, ignore the case and start after an entry.
    CHECK(30, W(0x14c, -1, L"g") == 1 && W(0x14c, 1, L"G") == 2 && A(0x14c, 2, "g") == 1);
    CHECK(31, W(0x14c, -1, L"x") == -1 && W(0x158, -1, L"g") == -1 && A(0x158, -1, "GREEK") == 2);
    CHECK(32, W(0x14d, -1, L"Ger") == 1 && W(0x147, 0, 0) == 1);
    CHECK(33, W(0x14d, -1, L"none") == -1 && W(0x147, 0, 0) == 1);

    // The selection stays on its entry.
    CHECK(40, A(0x14a, 0, "Dutch") == 0 && W(0x147, 0, 0) == 2 && W(0x150, 2, 0) == (L)data);
    CHECK(41, W(0x144, 0, 0) == 3 && W(0x147, 0, 0) == 1 && W(0x144, 7, 0) == -1);
    CHECK(42, W(0x144, 1, 0) == 2 && W(0x147, 0, 0) == -1 && W(0x146, 0, 0) == 2);
    CHECK(43, W(0x14e, 1, 0) == 1 && W(0x14b, 0, 0) == 0 && W(0x146, 0, 0) == 0 && W(0x147, 0, 0) == -1);

    // CBS_SORT applies to CB_ADDSTRING only.
    h = box(parent, instance, 2, 0x103);
    CHECK(50, h && W(0x143, 0, L"pear") == 0 && W(0x143, 0, L"Apple") == 0 && W(0x143, 0, L"mango") == 1);
    CHECK(51, W(0x14a, -1, L"banana") == 3 && W(0x148, 3, text) == 6 && same_w(text, L"banana"));
#ifdef _M_IX86
    // An ANSI procedure in front of the control receives ANSI requests.
    CHECK(60, W(0x14e, 3, 0) == 3 && IsWindowUnicode(h));
    CHECK(61, (before = (void *)SetWindowLongA(h, -4, (long)ansi)) && !IsWindowUnicode(h));
    CHECK(62, GetWindowTextA(h, narrow, 64) == 6 && same_a(narrow, "banana") && asked == 1);
    CHECK(63, SetWindowLongA(h, -4, (long)before) == (long)ansi && IsWindowUnicode(h));
    CHECK(64, GetWindowTextA(h, narrow, 64) == 6 && same_a(narrow, "banana") && asked == 1);
#endif
    DestroyWindow(parent);
    ExitProcess(0);
}
