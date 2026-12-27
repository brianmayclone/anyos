// SPDX-License-Identifier: MIT
// SetWindowText and GetWindowText ask the window procedure, also within one
// thread. Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { U style; H (__stdcall *proc)(H, U, H, H); int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; } Class;
API(H) GetModuleHandleW(const wchar_t *);
API(__declspec(noreturn) void) ExitProcess(U);
API(uint16_t) RegisterClassW(const Class *);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) DefWindowProcW(H, U, H, H);
API(int) SetWindowTextW(H, const wchar_t *);
API(int) SetWindowTextA(H, const char *);
API(int) GetWindowTextW(H, wchar_t *, int);
API(int) GetWindowTextA(H, char *, int);
API(int) GetWindowTextLengthW(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int set, asked, own;
static wchar_t last[20];
static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static H __stdcall proc(H h, U m, H w, H l) {
    if (m == 0x0c) {
        ++set;
        for (int i = 0; l && i < 19 && (last[i] = ((const wchar_t *)l)[i]); ++i) {}
        if (own) return 1; // keeps the text to itself
    }
    if (m == 0x0d) {
        ++asked;
        if (own && w > 2) return ((wchar_t *)l)[0] = 'm', ((wchar_t *)l)[1] = 'y', ((wchar_t *)l)[2] = 0, 2;
    }
    if (m == 0x0e && own) return 2;
    return DefWindowProcW(h, m, w, l);
}
void mainCRTStartup(void) {
    const H module = GetModuleHandleW(0);
    const Class c = {.proc = proc, .module = module, .name = L"text"};
    wchar_t text[20];
    char bytes[20];
    CHECK(RegisterClassW(&c));
    const H h = CreateWindowExW(0, L"text", L"First", 0x00cf0000, 0, 0, 200, 100, 0, 0, module, 0);
    CHECK(h && GetWindowTextW(h, text, 20) == 5 && same(text, L"First") && asked == 1);
    set = 0;
    CHECK(SetWindowTextW(h, L"Second") && set == 1 && same(last, L"Second"));
    CHECK(GetWindowTextLengthW(h) == 6 && GetWindowTextW(h, text, 4) == 3 && same(text, L"Sec"));
    // The procedure is a Unicode one. The narrow calls translate for it.
    CHECK(SetWindowTextA(h, "Gr\xfc\xdf" "e") && set == 2 && same(last, L"Gr\u00fc\u00dfe"));
    CHECK(GetWindowTextA(h, bytes, 20) == 5 && (uint8_t)bytes[2] == 0xfc && !bytes[5]);
    own = 1;
    CHECK(SetWindowTextW(h, L"hidden") && GetWindowTextLengthW(h) == 2);
    CHECK(GetWindowTextW(h, text, 20) == 2 && same(text, L"my") && GetWindowTextA(h, bytes, 20) == 2 && bytes[0] == 'm');
    own = 0;
    CHECK(GetWindowTextW(h, text, 20) == 5 && same(text, L"Gr\u00fc\u00dfe"));
    // Controls keep theirs, also one without a procedure of the program.
    const H edit = CreateWindowExW(0, L"EDIT", L"one", 0x40000000, 0, 0, 80, 20, h, 5, module, 0);
    CHECK(edit && SetWindowTextW(edit, L"three") && GetWindowTextLengthW(edit) == 5);
    CHECK(GetWindowTextW(edit, text, 20) == 5 && same(text, L"three"));
    CHECK(SetWindowTextW(h, 0) && !GetWindowTextLengthW(h) && !GetWindowTextW(h, text, 20) && !text[0]);
    CHECK(DestroyWindow(h) && !SetWindowTextW(h, L"gone"));
    ExitProcess(0);
}
