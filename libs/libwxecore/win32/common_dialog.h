// SPDX-License-Identifier: MIT
// What the dialogs of COMDLG32 share that WXE builds from ordinary controls:
// a dialog template in memory, a painted field and the hook of the program.
#pragma once
#include "control_kit.h"
typedef uintptr_t (__stdcall *DialogProc)(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall GetModuleHandleW(const u16 *);
DISPATCH_IMPORT int __stdcall MulDiv(int, int, int);
uintptr_t __stdcall GetParent(uintptr_t);
uintptr_t __stdcall GetDlgItem(uintptr_t, int);
u16 __stdcall RegisterClassW(const void *);
uintptr_t __stdcall LoadCursorW(uintptr_t, const u16 *);
intptr_t __stdcall DialogBoxIndirectParamW(uintptr_t, const void *, uintptr_t, DialogProc, uintptr_t);
int __stdcall EndDialog(uintptr_t, intptr_t);
uintptr_t __stdcall SendDlgItemMessageW(uintptr_t, int, u32, uintptr_t, uintptr_t);
int __stdcall SetDlgItemInt(uintptr_t, int, u32, int);
u32 __stdcall GetDlgItemInt(uintptr_t, int, int *, int);
int __stdcall SetDlgItemTextW(uintptr_t, int, const u16 *);
u32 __stdcall GetDlgItemTextW(uintptr_t, int, u16 *, int);
int __stdcall CheckDlgButton(uintptr_t, int, u32);
u32 __stdcall IsDlgButtonChecked(uintptr_t, int);
uintptr_t __stdcall CreateSolidBrush(u32);
uintptr_t __stdcall GetSysColorBrush(int);
int __stdcall FillRect(uintptr_t, const int *, uintptr_t);
int __stdcall FrameRect(uintptr_t, const int *, uintptr_t);

enum { WM_INITDIALOG = 0x110, WM_COMMAND = 0x111, IDOK = 1, IDCANCEL = 2 };
enum { PART_BUTTON = 0x80, PART_EDIT, PART_LABEL, PART_LIST, PART_FIELD = 0 }; // classes by number, or the own one
enum { DIALOG_SLOT = sizeof(uintptr_t) == 8 ? 16 : 8 }; // DWLP_USER
enum { TEMPLATE_UNITS = 1200 };

// DLGTEMPLATE, written in units of 16 bits. Positions are dialog units.
typedef struct { _Alignas(4) u16 unit[TEMPLATE_UNITS]; u32 n; const u16 *field; } Template;
static inline void template_text(Template *t, const u16 *s) { do t->unit[t->n++] = *s; while (*s++); }
static inline void template_long(Template *t, u32 v) { t->unit[t->n++] = (u16)v, t->unit[t->n++] = (u16)(v >> 16); }
static inline void template_place(Template *t, int x, int y, int w, int h) {
    t->unit[t->n++] = (u16)x, t->unit[t->n++] = (u16)y, t->unit[t->n++] = (u16)w, t->unit[t->n++] = (u16)h;
}
static inline void template_begin(Template *t, const u16 *title, const u16 *field, int w, int h) {
    static const u16 font[] = L"MS Shell Dlg";
    t->n = 0, t->field = field;
    template_long(t, 0x80c808c0); // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_CENTER | DS_MODALFRAME | DS_SETFONT
    template_long(t, 0);
    t->unit[t->n++] = 0; // the number of parts, see template_part
    template_place(t, 0, 0, w, h);
    t->unit[t->n++] = 0, t->unit[t->n++] = 0; // no menu, the class of dialogs
    template_text(t, title);
    t->unit[t->n++] = 8;
    template_text(t, font);
}
static inline void template_part(Template *t, int kind, int id, const u16 *text, u32 style, int x, int y, int w, int h) {
    if (t->n + 80 > TEMPLATE_UNITS) return;
    t->n += t->n & 1;
    template_long(t, 0x50000000 | style); // WS_CHILD | WS_VISIBLE
    template_long(t, 0);
    template_place(t, x, y, w, h);
    t->unit[t->n++] = (u16)id;
    if (kind == PART_FIELD) template_text(t, t->field);
    else t->unit[t->n++] = 0xffff, t->unit[t->n++] = (u16)kind;
    template_text(t, text);
    t->unit[t->n++] = 0;
    ++t->unit[4];
}
enum { PART_TAB = 0x10000, PART_GROUP = 0x20000, PART_DEFAULT = 1, PART_CHECK = 3, PART_BORDER = 0x800000 };
static inline void template_buttons(Template *t, int x, int y) {
    template_part(t, PART_BUTTON, IDOK, L"OK", PART_TAB | PART_DEFAULT, x, y, 50, 14);
    template_part(t, PART_BUTTON, IDCANCEL, L"Cancel", PART_TAB, x + 54, y, 50, 14);
}

// The painted field asks its dialog, which has its state in DIALOG_SLOT.
static inline void field_class(const u16 *name, DialogProc proc) {
    const struct {
        u32 style; DialogProc proc; int extra, more; uintptr_t module, icon, cursor, brush; const u16 *menu, *name;
    } kind = {3, proc, 0, 0, GetModuleHandleW(NULL), 0, LoadCursorW(0, (const u16 *)32512), 0, NULL, name};
    RegisterClassW(&kind); // it may be there already
}
static inline void *dialog_state(uintptr_t dialog) { return (void *)GetWindowLongPtrW(dialog, DIALOG_SLOT); }
static inline void paint_box(uintptr_t dc, const int *r, u32 color, int line) {
    const uintptr_t brush = CreateSolidBrush(color);
    FillRect(dc, r, brush);
    DeleteObject(brush);
    if (line >= 0) FrameRect(dc, r, GetSysColorBrush(line));
}
