// SPDX-License-Identifier: MIT
// A dialog with DS_CENTER opens in the middle of the work area. SDL
// measures it there and moves it when it sets the size of its message, so
// another place puts the message off the screen.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } Rect;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleW(const void *);
API int SystemParametersInfoW(U, U, void *, U);
API int GetWindowRect(H, Rect *);
API int DestroyWindow(H);
typedef intptr_t(__stdcall *Proc)(H, U, uintptr_t, intptr_t);
API H CreateDialogIndirectParamW(H, const void *, H, Proc, intptr_t);
// DLGTEMPLATE without items, menu, class and title
static _Alignas(4) struct { U style, extended; uint16_t items, x, y, w, h, menu, class_name, title; } dialog;
static intptr_t __stdcall proc(H h, U m, uintptr_t w, intptr_t l) {
    (void)h, (void)w, (void)l;
    return m == 0x110; // WM_INITDIALOG
}
static int away(int a, int b) { return a - b > 1 || b - a > 1; }
static int middle(U style, int *x, int *y, Rect *r) {
    dialog.style = 0x80c80000 | style; // popup, caption, system menu
    dialog.w = 200, dialog.h = 60;
    H h = CreateDialogIndirectParamW(GetModuleHandleW(0), &dialog, 0, proc, 0);
    if (!h || !GetWindowRect(h, r)) return 0;
    *x = (r->left + r->right) / 2, *y = (r->top + r->bottom) / 2;
    return DestroyWindow(h);
}
static U run(void) {
    Rect work, r;
    int x, y;
    if (!SystemParametersInfoW(0x30, 0, &work, 0)) return 1;
    if (!middle(0x800, &x, &y, &r)) return 2;
    if (away(x, (work.left + work.right) / 2)) return 3;
    if (away(y, (work.top + work.bottom) / 2)) return 4;
    if (r.left < work.left || r.top < work.top) return 5;
    return 0;
}
void mainCRTStartup(void) { ExitProcess(run()); }
