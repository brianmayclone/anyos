// SPDX-License-Identifier: MIT
// Type "sample" when SESSION ready appears. Verify the text during EN_CHANGE,
// then switch focus and check both the edit and the combo selection (#1955).
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t H;
typedef intptr_t L;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleW(const wchar_t *);
API H GetStdHandle(U);
API int WriteFile(H, const void *, U, U *, void *);
API unsigned short RegisterClassW(const void *);
API H CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API L DefWindowProcW(H, U, H, L);
API H SetFocus(H);
API H GetFocus(void);
API L SendMessageW(H, U, H, L);
API int GetWindowTextW(H, wchar_t *, int);
API H SetTimer(H, H, U, void *);
API int GetMessageW(void *, H, U, U);
API int TranslateMessage(const void *);
API L DispatchMessageW(const void *);

enum { WM_COMMAND = 0x111, WM_TIMER = 0x113, EN_CHANGE = 0x300, EDIT_ID = 101,
       CB_ADDSTRING = 0x143, CB_GETCURSEL = 0x147, CB_SETCURSEL = 0x14e };
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
static H edit;
static int complete;

static int sample(void) {
    wchar_t text[32];
    if (GetWindowTextW(edit, text, 32) != 6) return 0;
    for (U i = 0; i <= 6; ++i) if (text[i] != L"sample"[i]) return 0;
    return 1;
}

static L __stdcall window(H h, U msg, H w, L l) {
    if (msg == WM_COMMAND && (w >> 16) == EN_CHANGE && (w & 0xffff) == EDIT_ID && edit) {
        CHECK(21, (H)l == edit);
        complete = sample();
    }
    return DefWindowProcW(h, msg, w, l);
}

void mainCRTStartup(void) {
    struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; } wc =
        {.proc = window, .module = GetModuleHandleW(0), .brush = 6, .name = L"SessionFields"};
    CHECK(10, RegisterClassW(&wc));
    H root = CreateWindowExW(0, wc.name, L"Session fields", 0x10cf0000, 100, 100, 400, 200, 0, 0, wc.module, 0);
    CHECK(11, root);
    edit = CreateWindowExW(0, L"EDIT", L"", 0x50810000, 20, 20, 280, 28, root, EDIT_ID, wc.module, 0);
    H combo = CreateWindowExW(0, L"COMBOBOX", L"", 0x50210003, 20, 70, 280, 120, root, 102, wc.module, 0);
    CHECK(12, edit && combo);
    CHECK(13, SendMessageW(combo, CB_ADDSTRING, 0, (L)L"first") == 0);
    CHECK(14, SendMessageW(combo, CB_ADDSTRING, 0, (L)L"second") == 1);
    CHECK(15, SendMessageW(combo, CB_SETCURSEL, 1, 0) == 1);
    CHECK(16, SendMessageW(combo, CB_GETCURSEL, 0, 0) == 1);
    SetFocus(edit);
    CHECK(17, GetFocus() == edit);
    CHECK(18, SetTimer(root, 1, 30000, 0));
    const char ready[] = "SESSION ready\n";
    U done;
    CHECK(19, WriteFile(GetStdHandle((U)-11), ready, sizeof ready - 1, &done, 0) && done == sizeof ready - 1);
    struct { H h; U m; H w; L l; U time; int x, y; U more; } msg;
    while (!complete) {
        CHECK(20, GetMessageW(&msg, 0, 0, 0) > 0);
        if (msg.m == WM_TIMER && msg.h == root && msg.w == 1) ExitProcess(sample() ? 22 : 23);
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    SetFocus(combo);
    CHECK(24, GetFocus() == combo && SendMessageW(combo, CB_GETCURSEL, 0, 0) == 1);
    CHECK(25, SendMessageW(combo, CB_SETCURSEL, 0, 0) == 0);
    SetFocus(edit);
    CHECK(26, GetFocus() == edit && sample());
    CHECK(27, SendMessageW(combo, CB_GETCURSEL, 0, 0) == 0);
    ExitProcess(0);
}
