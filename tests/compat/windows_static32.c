// SPDX-License-Identifier: MIT
// PE32 SS_OWNERDRAW should send WM_DRAWITEM to the dialog procedure on
// every repaint. The top swatches are static controls, the lower one a button.
#include <stdint.h>
typedef uint32_t U;
typedef int (__stdcall *DialogProc)(U, U, U, U);
typedef struct {
    U type, id, item, action, state, window, dc;
    int rect[4];
    U data;
} DrawItem;
_Static_assert(sizeof(DrawItem) == 48, "PE32 DRAWITEMSTRUCT");
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const uint16_t *);
API void Sleep(U);
API U CreateDialogParamW(U, const uint16_t *, U, DialogProc, U);
API int DestroyWindow(U);
API U GetDlgItem(U, int);
API int GetClientRect(U, int *);
API int InvalidateRect(U, const int *, int);
API int UpdateWindow(U);
API int PeekMessageW(void *, U, U, U, U);
API int DispatchMessageW(const void *);
API U CreateSolidBrush(U);
API int FillRect(U, const int *, U);
API int DeleteObject(U);

API U GetDC(U);
API int ReleaseDC(U, U);
API U SetPixel(U, int, int, U);
API U GetPixel(U, int, int);

static U parent, painted;
static int __stdcall dialog(U h, U msg, U w, U l) {
    if (msg == 0x110) { // WM_INITDIALOG
        parent = h;
        return 1;
    }
    if (msg != 0x2b) return 0; // WM_DRAWITEM
    const DrawItem *d = (const DrawItem *)l;
    if (h != parent || w < 41 || w > 43 || !d || d->id != w) ExitProcess(20);
    if (d->type != (w == 43 ? 4u : 5u)) ExitProcess(21); // ODT_BUTTON / ODT_STATIC
    if (!(d->action & 1) || !!(d->state & 4) != (w == 42)) ExitProcess(22);
    if (!d->window || d->window != GetDlgItem(h, w) || !d->dc) ExitProcess(23);
    int rc[4];
    if (!GetClientRect(d->window, rc) || rc[0] || rc[1] || rc[2] <= 0 || rc[3] <= 0)
        ExitProcess(24);
    for (U i = 0; i < 4; ++i)
        if (d->rect[i] != rc[i]) ExitProcess(25);
    static const U colors[] = {0x479548, 0x929292, 0xd98927};
    U brush = CreateSolidBrush(colors[w - 41]);
    if (!brush || !FillRect(d->dc, d->rect, brush) || !DeleteObject(brush)) ExitProcess(26);
    // Drawing on the control itself belongs to the same picture.
    U own = GetDC(d->window);
    if (!own || SetPixel(own, 2, 3, 0x563412) != 0x563412 || GetPixel(d->dc, 2, 3) != 0x563412 ||
        !ReleaseDC(d->window, own)) ExitProcess(27);
    painted |= 1u << (w - 41);
    return 1;
}

void mainCRTStartup(void) {
    U h = CreateDialogParamW(GetModuleHandleW(0), (const uint16_t *)101, 0, dialog, 0);
    if (!h || h != parent) ExitProcess(10);
    if (!GetDlgItem(h, 44)) ExitProcess(11);
    for (U pass = 0; pass < 2; ++pass) {
        painted = 0;
        if (!InvalidateRect(h, 0, 1) || !UpdateWindow(h)) ExitProcess(12);
        for (U tick = 0; tick < 100 && painted != 7; ++tick) {
            U msg[12];
            for (U i = 0; i < 32 && PeekMessageW(msg, 0, 0, 0, 1); ++i)
                DispatchMessageW(msg);
            Sleep(5);
        }
        // Low three bits identify missing controls in dialog order.
        if (painted != 7) ExitProcess(32 + 8 * pass + (7 ^ painted));
    }
    Sleep(600);
    if (!DestroyWindow(h)) ExitProcess(13);
    ExitProcess(0);
}
