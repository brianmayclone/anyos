// SPDX-License-Identifier: MIT
// ChooseColor: the basic colors, sixteen of the program and any other by its
// parts of red, green and blue.
#include "common_dialog.h"
typedef struct {
    u32 size;
    uintptr_t owner, module;
    u32 color, *custom, flags;
    uintptr_t data;
    DialogProc hook;
    const void *template_name;
} ChooseColorInfo; // CHOOSECOLOR, the same for A and W but for the name
_Static_assert(sizeof(ChooseColorInfo) == (sizeof(uintptr_t) == 8 ? 72 : 36), "CHOOSECOLOR");
enum { CC_RGBINIT = 1, CC_ENABLEHOOK = 0x10, CC_TEMPLATES = 0x60 };
enum { BASIC = 48, CUSTOM = 16, ACROSS = 8 };
enum { ID_BASIC = 0x2d0, ID_CUSTOM, ID_SHOWN, ID_ADD, ID_RED, ID_GREEN, ID_BLUE };
typedef struct {
    ChooseColorInfo *info;
    u32 color, custom[CUSTOM];
    int slot, setting; // the custom color to replace, and own changes of the numbers
    int at[2];         // the marked cell of either table, or -1
} ColorDialog;

// Six rows from light to dark, with grays at the end.
static const u32 basic[BASIC] = {
    0x8080ff, 0x80ffff, 0x80ff80, 0x80ff00, 0xffff80, 0xff8000, 0xc080ff, 0xff80ff,
    0x0000ff, 0x00ffff, 0x00ff80, 0x40ff00, 0xffff00, 0xc08000, 0xc08080, 0xff00ff,
    0x404080, 0x4080ff, 0x00ff00, 0x808000, 0x804000, 0xff8080, 0x400080, 0x8000ff,
    0x000080, 0x0080ff, 0x008000, 0x408000, 0xff0000, 0xa00000, 0x800080, 0xff0080,
    0x000040, 0x004080, 0x004000, 0x404000, 0x800000, 0x400000, 0x400040, 0x800040,
    0x000000, 0x008080, 0x408080, 0x808080, 0x808040, 0xc0c0c0, 0x400040, 0xffffff,
};
static void mark(ColorDialog *d) {
    d->at[0] = d->at[1] = -1;
    for (int i = BASIC; i--;) if (basic[i] == d->color) d->at[0] = i;
    if (d->at[0] < 0) for (int i = CUSTOM; i--;) if (d->custom[i] == d->color) d->at[1] = i;
}
static void show(uintptr_t h, ColorDialog *d, int numbers) {
    mark(d);
    for (int id = ID_BASIC; id <= ID_SHOWN; ++id) InvalidateRect(GetDlgItem(h, id), NULL, 0);
    if (!numbers) return;
    d->setting = 1;
    for (int i = 0; i < 3; ++i) SetDlgItemInt(h, ID_RED + i, d->color >> 8 * i & 255, 0);
    d->setting = 0;
}
static void cell(const int *area, int rows, int i, int *r) {
    const int x = i % ACROSS, y = i / ACROSS;
    r[0] = area[2] * x / ACROSS + 2, r[2] = area[2] * (x + 1) / ACROSS - 2;
    r[1] = area[3] * y / rows + 2, r[3] = area[3] * (y + 1) / rows - 2;
}
static uintptr_t __stdcall field(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    const uintptr_t dialog = GetParent(h);
    ColorDialog *d = dialog_state(dialog);
    if (!d) return DefWindowProcW(h, m, w, l);
    const int id = (int)GetWindowLongPtrW(h, -12), table = id == ID_CUSTOM, count = id == ID_SHOWN ? 1 : table ? CUSTOM : BASIC;
    const int rows = count == 1 ? 1 : count / ACROSS;
    const u32 *colors = id == ID_SHOWN ? &d->color : table ? d->custom : basic;
    int area[4], pick = -1;
    GetClientRect(h, area);
    switch (m) {
    case 0x14: return 1; // WM_ERASEBKGND
    case 0x0f: { // WM_PAINT
        _Alignas(8) unsigned char paint[96];
        const uintptr_t dc = BeginPaint(h, paint);
        FillRect(dc, area, GetSysColorBrush(COLOR_FACE));
        if (count == 1) paint_box(dc, area, d->color, COLOR_LINE);
        else for (int i = 0; i < count; ++i) {
            int r[4], outer[4];
            cell(area, rows, i, r);
            paint_box(dc, r, colors[i], COLOR_LINE);
            if (i != d->at[table]) continue;
            for (int k = 0; k < 4; ++k) outer[k] = r[k] + (k < 2 ? -2 : 2);
            FrameRect(dc, outer, GetSysColorBrush(COLOR_LIT));
            for (int k = 0; k < 4; ++k) outer[k] = r[k] + (k < 2 ? -1 : 1);
            FrameRect(dc, outer, GetSysColorBrush(COLOR_LIT));
        }
        EndPaint(h, paint);
        return 0;
    }
    case 0x87: return count == 1 ? 0x100 : 1; // WM_GETDLGCODE: DLGC_STATIC, DLGC_WANTARROWS
    case 0x201: case 0x203: { // WM_LBUTTONDOWN, WM_LBUTTONDBLCLK
        const int x = (int16_t)l, y = (int16_t)(l >> 16);
        if (count == 1 || x < 0 || y < 0 || x >= area[2] || y >= area[3]) return 0;
        SetFocus(h);
        pick = y * rows / area[3] * ACROSS + x * ACROSS / area[2];
        break;
    }
    case 0x100: { // WM_KEYDOWN
        static const int step[] = {-1, -ACROSS, 1, ACROSS}; // left, up, right, down
        if (count == 1 || w < 0x25 || w > 0x28) break;
        pick = d->at[table] < 0 ? 0 : d->at[table] + step[w - 0x25];
        if (pick < 0 || pick >= count) return 0;
        break;
    }
    }
    if (pick < 0) return DefWindowProcW(h, m, w, l);
    d->color = colors[pick];
    if (table) d->slot = pick;
    show(dialog, d, 1);
    // The clicked cell counts, even if another one has the same color.
    d->at[!table] = -1, d->at[table] = pick;
    if (m == 0x203) EndDialog(dialog, IDOK);
    return 0;
}
// What the numbers say now. The hook of a program may have changed them right
// before it presses a button, and their EN_CHANGE is still on its way.
static void typed(uintptr_t h, ColorDialog *d) {
    u32 color = 0;
    for (int i = 0; i < 3; ++i) {
        const u32 part = GetDlgItemInt(h, ID_RED + i, NULL, 0);
        color |= (part > 255 ? 255 : part) << 8 * i;
    }
    d->color = color;
}
static uintptr_t __stdcall color_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    if (m == WM_INITDIALOG) {
        ColorDialog *d = (ColorDialog *)l;
        SetWindowLongPtrW(h, DIALOG_SLOT, l);
        for (int i = 0; i < 3; ++i) SendDlgItemMessageW(h, ID_RED + i, 0xc5, 3, 0); // EM_SETLIMITTEXT
        show(h, d, 1);
        if (d->info->hook) d->info->hook(h, m, w, (uintptr_t)d->info);
        return 1;
    }
    ColorDialog *d = dialog_state(h);
    if (!d) return 0;
    if (d->info->hook && d->info->hook(h, m, w, l)) return 1;
    if (m != WM_COMMAND) return 0;
    const int id = (int)(w & 0xffff), what = (int)(w >> 16 & 0xffff);
    if (id >= ID_RED && id <= ID_BLUE && what == 0x300 && !d->setting) { // EN_CHANGE
        const int shift = 8 * (id - ID_RED);
        const u32 part = GetDlgItemInt(h, id, NULL, 0);
        d->color = (d->color & ~(255u << shift)) | (part > 255 ? 255 : part) << shift;
        show(h, d, part > 255);
    } else if (id == ID_ADD && !what) {
        typed(h, d);
        d->custom[d->slot] = d->color;
        d->slot = (d->slot + 1) % CUSTOM;
        show(h, d, 0);
    } else if ((id == IDOK || id == IDCANCEL) && !what) {
        if (id == IDOK) typed(h, d);
        EndDialog(h, id);
    } else return 0;
    return 1;
}
static int choose(ChooseColorInfo *info) {
    static const u16 name[] = L"WxeColorField";
    if (!info || info->size != sizeof *info || info->flags & CC_TEMPLATES) {
        SetLastError(87);
        return 0;
    }
    struct { ColorDialog d; Template t; } *s = allocate(sizeof *s);
    if (!s) return 0;
    ColorDialog *d = &s->d;
    Template *t = &s->t;
    d->info = info;
    const DialogProc hook = info->hook;
    if (!(info->flags & CC_ENABLEHOOK)) info->hook = NULL;
    d->color = info->flags & CC_RGBINIT ? info->color & 0xffffff : 0;
    for (int i = 0; i < CUSTOM; ++i) d->custom[i] = info->custom ? info->custom[i] & 0xffffff : 0xffffff;
    field_class(name, field);
    template_begin(t, L"Color", name, 238, 168);
    template_part(t, PART_LABEL, 0xffff, L"&Basic colors:", 0, 7, 7, 130, 9);
    template_part(t, PART_FIELD, ID_BASIC, L"", PART_TAB, 7, 18, 140, 84);
    template_part(t, PART_LABEL, 0xffff, L"&Custom colors:", 0, 7, 108, 130, 9);
    template_part(t, PART_FIELD, ID_CUSTOM, L"", PART_TAB, 7, 119, 140, 28);
    template_part(t, PART_FIELD, ID_SHOWN, L"", 0, 157, 18, 74, 30);
    static const u16 *const parts[] = {L"&Red:", L"&Green:", L"Bl&ue:"};
    for (int i = 0; i < 3; ++i) {
        template_part(t, PART_LABEL, 0xffff, parts[i], 0, 157, 56 + 16 * i, 32, 9);
        template_part(t, PART_EDIT, ID_RED + i, L"", PART_TAB | PART_BORDER | 0x2000, 195, 54 + 16 * i, 36, 12); // ES_NUMBER
    }
    template_part(t, PART_BUTTON, ID_ADD, L"&Add to Custom Colors", PART_TAB, 153, 119, 80, 14);
    template_buttons(t, 128, 149);
    const int chosen = DialogBoxIndirectParamW(GetModuleHandleW(NULL), t->unit, info->owner, color_proc, (uintptr_t)d) == IDOK;
    info->hook = hook;
    // Windows keeps new custom colors even if the dialog was cancelled.
    if (info->custom) for (int i = 0; i < CUSTOM; ++i) info->custom[i] = d->custom[i];
    if (chosen) info->color = d->color;
    release(s);
    return chosen;
}
int WIN(ChooseColorW, 4) ChooseColorW(ChooseColorInfo *info) { return choose(info); }
int WIN(ChooseColorA, 4) ChooseColorA(ChooseColorInfo *info) { return choose(info); }
