// SPDX-License-Identifier: MIT
// A program puts a procedure of its own before an edit field, as address
// fields do. Posted keys reach it. With the argument "keys" somebody clicks the
// field and types: GetFocus names the field, the page that had the focus is
// told, and Enter arrives as a key and as a character.
#include <stddef.h>
#include <stdint.h>
#define API(t) __declspec(dllimport) t __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(void) ExitProcess(U);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(H) GetModuleHandleW(const wchar_t *);
API(wchar_t *) GetCommandLineW(void);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(U) RegisterClassW(const void *);
API(H) DefWindowProcW(H, U, H, H);
API(int) GetMessageW(void *, H, U, U);
API(int) PeekMessageW(void *, H, U, U, U);
API(int) TranslateMessage(const void *);
API(H) DispatchMessageW(const void *);
API(H) DispatchMessageA(const void *);
API(int) PostMessageW(H, U, H, H);
API(H) GetFocus(void);
API(H) SetFocus(H);
API(H) SetTimer(H, H, U, void *);
API(H) CallWindowProcW(H, H, U, H, H);
#ifdef _M_IX86
API(H) SetWindowLongW(H, int, H);
#define SetWindowLongPtrW SetWindowLongW
#else
API(H) SetWindowLongPtrW(H, int, H);
#endif
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { KEYDOWN = 0x100, CHARACTER = 0x102, SETFOCUS = 7, KILLFOCUS = 8, PRESSED = 0x201, TIMER = 0x113 };
typedef struct { H h; U m; H w, l; U time; int x, y; U more; } Message;
static H page, field, before;
static int field_enter, field_char, field_set, field_kill, page_set, page_kill, page_key, focus_right;

static void say(const char *text) {
    U n = 0, done;
    while (text[n]) ++n;
    WriteFile(GetStdHandle((U)-11), text, n, &done, 0);
}
static H __stdcall in_field(H h, U m, H w, H l) {
    if (m == KEYDOWN && w == 13) ++field_enter, focus_right = GetFocus() == h;
    if (m == CHARACTER && w == 13) ++field_char;
    if (m == SETFOCUS) ++field_set;
    if (m == KILLFOCUS) ++field_kill;
    return CallWindowProcW(before, h, m, w, l);
}
static H __stdcall window(H h, U m, H w, H l) {
    if (h == page && page) {
        if (m == PRESSED) SetFocus(h);
        if (m == SETFOCUS) ++page_set;
        if (m == KILLFOCUS) ++page_kill;
        if (m == KEYDOWN && w == 'Q') ++page_key;
    }
    return DefWindowProcW(h, m, w, l);
}
void mainCRTStartup(void) {
    struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; } wc =
        {.proc = window, .module = GetModuleHandleW(0), .brush = 6, .name = L"FieldKeys"};
    CHECK(RegisterClassW(&wc));
    H root = CreateWindowExW(0, wc.name, L"Field keys", 0x10cf0000, 100, 100, 500, 240, 0, 0, wc.module, 0);
    page = CreateWindowExW(0, wc.name, L"", 0x50800000, 20, 20, 300, 50, root, 1, wc.module, 0);
    field = CreateWindowExW(0, L"EDIT", L"", 0x50810000, 20, 100, 300, 30, root, 2, wc.module, 0);
    CHECK(root && page && field && (before = SetWindowLongPtrW(field, -4, (H)in_field)));

    Message m;
    CHECK(PostMessageW(field, KEYDOWN, 13, 1) && PeekMessageW(&m, field, KEYDOWN, KEYDOWN, 1) && m.h == field);
    DispatchMessageW(&m);
    CHECK(field_enter == 1);
    DispatchMessageA(&m);
    CHECK(field_enter == 2);

    const wchar_t *end = GetCommandLineW();
    while (*end) ++end;
    if (end[-1] != 's') ExitProcess(0);
    SetFocus(page);
    CHECK(GetFocus() == page && page_set == 1);
    field_enter = 0;
    SetTimer(root, 1, 40000, 0);
    say("FIELD ready\n");
    // Click the field, Enter, click the page, Q.
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        CHECK(m.m != TIMER || m.h != root);
        TranslateMessage(&m);
        DispatchMessageW(&m);
        if (field_enter) {
            CHECK(focus_right && field_set == 1);
            CHECK(page_kill == 1);
        }
        if (page_key) {
            const int seen[4] = {field_enter, field_set, field_kill, page_set};
            char line[] = "enter 0 set 0 kill 0 page 0\n";
            for (int i = 0, at[4] = {6, 12, 19, 26}; i < 4; ++i) line[at[i]] += (char)(seen[i] % 10);
            say(line);
            CHECK(field_enter == 1 && field_char == 1 && field_kill == 1 && page_set == 2);
            CHECK(GetFocus() == page);
            ExitProcess(0);
        }
    }
    ExitProcess(1);
}
