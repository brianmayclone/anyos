// SPDX-License-Identifier: MIT
// CreateDialogIndirectParam: a program has several dialogs with windows of
// their own at once, each with its own controls. Owned ones end with their owner.
// Exits with 0, or the number of the failed step.
#include <windows.h>
#include <stddef.h>
#include <stdio.h>

enum { OPEN = 24, ROUNDS = 200, BUTTON = 7 };
static HWND ended[OPEN + 2];
static DWORD error;
static int failed, ends, clicks;
static void check(int ok, int step) {
    if (!ok && !failed) failed = step, error = GetLastError();
}
static const struct {
    DLGTEMPLATE t;
    WORD menu, cls, title;
    DLGITEMTEMPLATE item;
    WORD item_class[2], item_title, extra;
} box = {{WS_POPUP | WS_CAPTION, 0, 1, 10, 10, 90, 40}, 0, 0, 0,
         {WS_CHILD | WS_VISIBLE, 0, 5, 5, 40, 14, BUTTON}, {0xffff, 0x80}, 0, 0};

_Static_assert(offsetof(__typeof__(box), item) == 24, "items start at a DWORD");
static HWND open_box(HWND owner, LPARAM number, DLGPROC proc) {
    return CreateDialogIndirectParamA(GetModuleHandleA(NULL), &box.t, owner, proc, number);
}
static INT_PTR CALLBACK plain(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_INITDIALOG) return SetWindowLongPtrA(h, GWLP_USERDATA, l), TRUE;
    if (m == WM_COMMAND && LOWORD(w) == BUTTON) clicks += (int)GetWindowLongPtrA(h, GWLP_USERDATA);
    if (m == WM_DESTROY && ends < OPEN + 2) ended[ends++] = h;
    return FALSE;
}
// Ends itself while it opens and opens another dialog at once.
static HWND second;
static INT_PTR CALLBACK hasty(HWND h, UINT m, WPARAM w, LPARAM l) {
    (void)w, (void)l;
    if (m != WM_INITDIALOG) return FALSE;
    DestroyWindow(h);
    second = open_box(NULL, 1, plain);
    return FALSE;
}

int main(void) {
    HWND back = open_box(NULL, 0, plain), front[OPEN];
    check(back != NULL, 1);
    for (int i = 0; i < OPEN; ++i) {
        front[i] = open_box(back, i + 1, plain);
        check(front[i] && front[i] != back, 2);
        check(GetWindow(front[i], GW_OWNER) == back, 13);
        check(GetDlgItem(front[i], BUTTON) != NULL, 3);
    }
    for (int i = 0; i < OPEN; ++i) {
        ShowWindow(front[i], SW_SHOWNOACTIVATE);
        check(IsWindowVisible(front[i]), 4);
        SendMessageA(front[i], WM_COMMAND, BUTTON, (LPARAM)GetDlgItem(front[i], BUTTON));
    }
    MSG m;
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
    check(clicks == OPEN * (OPEN + 1) / 2, 5);
    check(DestroyWindow(front[3]) && !IsWindow(front[3]) && IsWindow(front[4]), 6);
    check(DestroyWindow(back), 7);
    for (int i = 0; i < OPEN; ++i) check(!IsWindow(front[i]), 8);
    check(ends == OPEN + 1, 9);
    for (int i = 0; i < ROUNDS; ++i) {
        HWND h = open_box(NULL, 1, plain);
        check(h && DestroyWindow(h), 10);
    }
    open_box(NULL, 0, hasty);
    check(second && IsWindow(second) && GetDlgItem(second, BUTTON), 11);
    check(DestroyWindow(second), 12);
    if (failed) printf("step %d, error %lu\n", failed, error);
    return failed;
}
