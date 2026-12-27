// SPDX-License-Identifier: MIT
// ChooseFont: family, style and size with a sample, and the effects.
#include "common_dialog.h"
typedef struct {
    int height, width, escapement, orientation, weight;
    unsigned char italic, underline, strikeout, charset, output, clip, quality, pitch;
    u16 face[32];
} FontW; // LOGFONTW
enum { FONT_PREFIX = 28, FACE = 32 };
_Static_assert(offsetof(FontW, face) == FONT_PREFIX && sizeof(FontW) == 92, "LOGFONTW");
typedef struct {
    u32 size;
    uintptr_t owner, dc;
    void *font;
    int points;
    u32 flags, color;
    uintptr_t data;
    DialogProc hook;
    const void *template_name;
    uintptr_t module;
    void *style;
    u16 type, pad;
    int least, most;
} ChooseFontInfo; // CHOOSEFONT, the same for A and W but for the texts
_Static_assert(sizeof(ChooseFontInfo) == (sizeof(uintptr_t) == 8 ? 104 : 60), "CHOOSEFONT");
typedef struct {
    u32 size;
    uintptr_t owner, module;
    u32 color, *custom, flags;
    uintptr_t data, hook;
    const void *template_name;
} ColorRequest;
int __stdcall ChooseColorW(ColorRequest *);
uintptr_t __stdcall GetDC(uintptr_t);
int __stdcall ReleaseDC(uintptr_t, uintptr_t);
int __stdcall GetDeviceCaps(uintptr_t, int);
int __stdcall GetTextMetricsW(uintptr_t, void *);
uintptr_t __stdcall CreateFontIndirectW(const FontW *);
int __stdcall EnumFontFamiliesExW(uintptr_t, const FontW *, void *, uintptr_t, u32);
int __stdcall EnableWindow(uintptr_t, int);
u32 __stdcall MessageBoxW(uintptr_t, const u16 *, const u16 *, u32);

enum { CF_ENABLEHOOK = 8, CF_TEMPLATES = 0x30, CF_INIT = 0x40, CF_USESTYLE = 0x80, CF_EFFECTS = 0x100, CF_LIMITSIZE = 0x2000,
       CF_FIXED = 0x4000, CF_NOFACE = 0x80000, CF_NOSTYLE = 0x100000, CF_NOSIZE = 0x200000 };
enum { LB_ADDSTRING = 0x180, LB_SETCURSEL = 0x186, LB_GETCURSEL = 0x188, LB_GETTEXT = 0x189, LB_GETTEXTLEN = 0x18a, LB_FINDSTRINGEXACT = 0x1a2 };
enum { ID_FACE = 0x470, ID_STYLE, ID_SIZE, ID_SIZES, ID_STRIKE, ID_LINE, ID_COLOR, ID_SAMPLE };
enum { STYLES = 4, LONGEST = 1638 };
static const u16 *const style_names[STYLES] = {L"Regular", L"Italic", L"Bold", L"Bold Italic"};
static const unsigned char sizes[] = {8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72};
typedef struct {
    ChooseFontInfo *info;
    FontW font;
    u32 color, custom[16];
    int points, weight, setting; // the weight that "Regular" or "Bold" stands for
} FontDialog;

static int resolution(uintptr_t dc) {
    const uintptr_t screen = dc ? 0 : GetDC(0);
    const int dots = GetDeviceCaps(dc ? dc : screen, 90); // LOGPIXELSY
    if (screen) ReleaseDC(0, screen);
    return dots > 0 ? dots : 96;
}
static int points_of(const FontW *f) {
    int height = -f->height;
    if (height < 0) { // a line of this height, take off the room above the letters
        int metrics[20] = {0};
        const uintptr_t dc = CreateCompatibleDC(0), made = CreateFontIndirectW(f), old = SelectObject(dc, made);
        GetTextMetricsW(dc, metrics);
        SelectObject(dc, old), DeleteObject(made), DeleteDC(dc);
        height = f->height - (metrics[3] > 0 && metrics[3] < f->height ? metrics[3] : 0);
    }
    return height ? MulDiv(height, 72, resolution(0)) : 0;
}
static int style_of_font(const FontW *f) { return (f->weight >= 600 ? 2 : 0) | (f->italic ? 1 : 0); }
static int __stdcall add_family(const FontW *f, const void *metrics, u32 type, uintptr_t list) {
    (void)metrics, (void)type;
    if (f->face[0] != '@' && (int)SendMessageW(list, LB_FINDSTRINGEXACT, UINTPTR_MAX, (uintptr_t)f->face) < 0)
        SendMessageW(list, LB_ADDSTRING, 0, (uintptr_t)f->face);
    return 1;
}
static void fill(uintptr_t h, FontDialog *d) {
    static const FontW monospaced = {.face = L"JetBrains Mono"};
    const uintptr_t faces = GetDlgItem(h, ID_FACE), dc = GetDC(0);
    const FontW all = {.charset = 1};
    if (!(d->info->flags & CF_FIXED)) EnumFontFamiliesExW(dc, &all, add_family, faces, 0);
    add_family(&monospaced, NULL, 0, faces); // the enumeration names only the font of the desktop
    ReleaseDC(0, dc);
    for (int i = 0; i < STYLES; ++i) SendDlgItemMessageW(h, ID_STYLE, LB_ADDSTRING, 0, (uintptr_t)style_names[i]);
    for (unsigned i = 0; i < sizeof sizes; ++i) {
        const u16 text[] = {sizes[i] / 10 ? '0' + sizes[i] / 10 : '0' + sizes[i], sizes[i] / 10 ? '0' + sizes[i] % 10 : 0, 0};
        SendDlgItemMessageW(h, ID_SIZES, LB_ADDSTRING, 0, (uintptr_t)text);
    }
}
static void select_size(uintptr_t h, const FontDialog *d) {
    int at = -1;
    for (unsigned i = 0; i < sizeof sizes; ++i) if (sizes[i] == d->points) at = (int)i;
    SendDlgItemMessageW(h, ID_SIZES, LB_SETCURSEL, (uintptr_t)(intptr_t)at, 0);
}
static void apply(uintptr_t h, FontDialog *d) {
    if (d->points) d->font.height = -MulDiv(d->points, resolution(0), 72);
    InvalidateRect(GetDlgItem(h, ID_SAMPLE), NULL, 0);
}
static void begin(uintptr_t h, FontDialog *d) {
    const u32 flags = d->info->flags;
    d->setting = 1;
    fill(h, d);
    // A name that the system replaces selects nothing and stays until another is chosen.
    if (!(flags & CF_NOFACE) && d->font.face[0]) {
        const intptr_t at = (int)SendDlgItemMessageW(h, ID_FACE, LB_FINDSTRINGEXACT, UINTPTR_MAX, (uintptr_t)d->font.face);
        if (at >= 0) SendDlgItemMessageW(h, ID_FACE, LB_SETCURSEL, (uintptr_t)at, 0);
    }
    if (!(flags & CF_NOSTYLE)) SendDlgItemMessageW(h, ID_STYLE, LB_SETCURSEL, (uintptr_t)style_of_font(&d->font), 0);
    if (!(flags & CF_NOSIZE) && d->points) SetDlgItemInt(h, ID_SIZE, (u32)d->points, 0), select_size(h, d);
    if (flags & CF_EFFECTS) {
        CheckDlgButton(h, ID_STRIKE, d->font.strikeout != 0);
        CheckDlgButton(h, ID_LINE, d->font.underline != 0);
    }
    d->setting = 0;
    apply(h, d);
}
static uintptr_t __stdcall sample(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    FontDialog *d = dialog_state(GetParent(h));
    if (m == 0x14 && d) return 1; // WM_ERASEBKGND
    if (m != 0x0f || !d) return DefWindowProcW(h, m, w, l);
    _Alignas(8) unsigned char paint[96];
    int area[4];
    GetClientRect(h, area);
    const uintptr_t dc = BeginPaint(h, paint), font = CreateFontIndirectW(&d->font), old = SelectObject(dc, font);
    paint_box(dc, area, GetSysColor(COLOR_WINDOW), COLOR_LINE);
    SetBkMode(dc, 1);
    SetTextColor(dc, d->info->flags & CF_EFFECTS ? d->color : GetSysColor(COLOR_TEXT));
    int inner[4] = {area[0] + 2, area[1] + 2, area[2] - 2, area[3] - 2};
    DrawTextW(dc, L"AaBbYyZz 123", -1, inner, 0x825); // centered, one line, no prefix
    SelectObject(dc, old), DeleteObject(font);
    EndPaint(h, paint);
    return 0;
}
static int accept(uintptr_t h, FontDialog *d) {
    const ChooseFontInfo *info = d->info;
    const int limited = info->flags & CF_LIMITSIZE && info->most >= info->least;
    const int least = limited && info->least > 1 ? info->least : 1, most = limited ? info->most : LONGEST;
    if (info->flags & CF_NOSIZE && !d->points) return 1;
    if (d->points >= least && d->points <= most) return 1;
    u16 text[80];
    int n = 0;
    for (const u16 *p = L"The size must be a number from "; *p; ++p) text[n++] = *p;
    for (int k = 0; k < 2; ++k) {
        int v = k ? most : least, scale = 1;
        while (v / scale > 9) scale *= 10;
        for (; scale; scale /= 10) text[n++] = (u16)('0' + v / scale % 10);
        for (const u16 *p = k ? L"." : L" to "; *p; ++p) text[n++] = *p;
    }
    text[n] = 0;
    MessageBoxW(h, text, L"Font", 0x30);
    SetFocus(GetDlgItem(h, ID_SIZE));
    return 0;
}
static uintptr_t __stdcall font_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    if (m == WM_INITDIALOG) {
        FontDialog *d = (FontDialog *)l;
        SetWindowLongPtrW(h, DIALOG_SLOT, l);
        begin(h, d);
        if (d->info->hook) d->info->hook(h, m, w, (uintptr_t)d->info);
        return 1;
    }
    FontDialog *d = dialog_state(h);
    if (!d) return 0;
    if (d->info->hook && d->info->hook(h, m, w, l)) return 1;
    if (m != WM_COMMAND || d->setting) return 0;
    const int id = (int)(w & 0xffff), what = (int)(w >> 16 & 0xffff);
    const int at = id >= ID_FACE && id <= ID_SIZES && id != ID_SIZE ? (int)SendDlgItemMessageW(h, id, LB_GETCURSEL, 0, 0) : -1;
    if (id == IDOK && !what && !(d->info->flags & CF_NOSIZE)) {
        // The hook of a program may have changed the size right before it
        // presses the button, and its EN_CHANGE is still on its way.
        const u32 typed = GetDlgItemInt(h, ID_SIZE, NULL, 0);
        d->points = typed <= LONGEST ? (int)typed : LONGEST + 1;
        apply(h, d);
    }
    if (at >= 0 && what == 2) { // LBN_DBLCLK
        if (accept(h, d)) EndDialog(h, IDOK);
        return 1;
    }
    if (at >= 0 && what == 1) { // LBN_SELCHANGE
        if (id == ID_FACE) {
            if (SendDlgItemMessageW(h, id, LB_GETTEXTLEN, (uintptr_t)at, 0) >= FACE) return 1;
            __builtin_memset(d->font.face, 0, sizeof d->font.face);
            SendDlgItemMessageW(h, id, LB_GETTEXT, (uintptr_t)at, (uintptr_t)d->font.face);
            d->font.pitch = d->font.face[0] == 'J' ? 0x31 : 0x22; // fixed or variable
        } else if (id == ID_STYLE) {
            d->font.italic = at & 1;
            // Other weights such as 300 come back with their own group.
            d->font.weight = (d->weight >= 600) == (at >> 1) && d->weight ? d->weight : at >> 1 ? 700 : 400;
        } else {
            d->points = sizes[at];
            d->setting = 1, SetDlgItemInt(h, ID_SIZE, (u32)d->points, 0), d->setting = 0;
        }
    } else if (id == ID_SIZE && what == 0x300) { // EN_CHANGE
        const u32 typed = GetDlgItemInt(h, id, NULL, 0);
        d->points = typed <= LONGEST ? (int)typed : LONGEST + 1;
        select_size(h, d);
        if (!typed || typed > 200) return 1; // still typing, or more than the sample shows
    } else if (id == ID_STRIKE && !what) d->font.strikeout = IsDlgButtonChecked(h, id) == 1;
    else if (id == ID_LINE && !what) d->font.underline = IsDlgButtonChecked(h, id) == 1;
    else if (id == ID_COLOR && !what) {
        ColorRequest request = {.size = sizeof request, .owner = h, .color = d->color, .custom = d->custom, .flags = 1};
        if (ChooseColorW(&request)) d->color = request.color;
    } else if ((id == IDOK && !what && accept(h, d)) || (id == IDCANCEL && !what)) {
        EndDialog(h, id);
        return 1;
    } else return 0;
    apply(h, d);
    return 1;
}
static void lay_out(Template *t, const u16 *name, u32 flags) {
    enum { DISABLED = 0x8000000, LIST = PART_TAB | PART_BORDER | 0x200101 }; // WS_VSCROLL, LBS_NOTIFY, LBS_NOINTEGRALHEIGHT
    const u32 face = flags & CF_NOFACE ? DISABLED : 0, style = flags & CF_NOSTYLE ? DISABLED : 0, size = flags & CF_NOSIZE ? DISABLED : 0;
    const int effects = (flags & CF_EFFECTS) != 0;
    template_begin(t, L"Font", name, 252, 178);
    template_part(t, PART_LABEL, 0xffff, L"&Font:", 0, 7, 7, 100, 9);
    template_part(t, PART_LIST, ID_FACE, L"", LIST | face, 7, 18, 112, 72);
    template_part(t, PART_LABEL, 0xffff, L"Font st&yle:", 0, 125, 7, 70, 9);
    template_part(t, PART_LIST, ID_STYLE, L"", LIST | style, 125, 18, 70, 72);
    template_part(t, PART_LABEL, 0xffff, L"&Size:", 0, 201, 7, 44, 9);
    template_part(t, PART_EDIT, ID_SIZE, L"", PART_TAB | PART_BORDER | 0x2000 | size, 201, 18, 44, 12);
    template_part(t, PART_LIST, ID_SIZES, L"", LIST | size, 201, 32, 44, 58);
    if (effects) {
        template_part(t, PART_BUTTON, ID_STRIKE, L"Stri&keout", PART_TAB | PART_CHECK, 7, 100, 70, 10);
        template_part(t, PART_BUTTON, ID_LINE, L"&Underline", PART_TAB | PART_CHECK, 7, 114, 70, 10);
        template_part(t, PART_BUTTON, ID_COLOR, L"&Color...", PART_TAB, 7, 130, 60, 14);
    }
    template_part(t, PART_FIELD, ID_SAMPLE, L"", 0, effects ? 84 : 7, 98, effects ? 161 : 238, 50);
    template_buttons(t, 141, 157);
}
static void give_style(void *to, int style, int ansi) {
    for (int i = 0;; ++i) {
        if (ansi) ((char *)to)[i] = (char)style_names[style][i];
        else ((u16 *)to)[i] = style_names[style][i];
        if (!style_names[style][i]) return;
    }
}
static int choose(ChooseFontInfo *info, int ansi) {
    static const u16 name[] = L"WxeFontSample";
    if (!info || info->size != sizeof *info || !info->font || info->flags & CF_TEMPLATES ||
        (info->flags & CF_USESTYLE && !info->style)) {
        SetLastError(87);
        return 0;
    }
    struct { FontDialog d; Template t; } *s = allocate(sizeof *s);
    if (!s) return 0;
    FontDialog *d = &s->d;
    char *given = (char *)info->font + FONT_PREFIX;
    d->info = info;
    if (info->flags & CF_INIT) {
        __builtin_memcpy(&d->font, info->font, FONT_PREFIX);
        if (ansi) MultiByteToWideChar(0, 0, given, -1, d->font.face, FACE);
        else __builtin_memcpy(d->font.face, given, sizeof d->font.face);
        d->font.face[FACE - 1] = 0;
        d->points = points_of(&d->font);
        d->weight = d->font.weight;
    } else {
        for (int i = 0; L"Inter"[i]; ++i) d->font.face[i] = L"Inter"[i];
        d->font.weight = 400, d->points = 10;
    }
    if (!(info->flags & CF_EFFECTS)) d->font.strikeout = d->font.underline = 0;
    d->color = info->flags & CF_EFFECTS ? info->color & 0xffffff : 0;
    for (int i = 0; i < 16; ++i) d->custom[i] = 0xffffff;
    const DialogProc hook = info->hook;
    if (!(info->flags & CF_ENABLEHOOK)) info->hook = NULL;
    field_class(name, sample);
    lay_out(&s->t, name, info->flags);
    const int chosen =
        DialogBoxIndirectParamW(GetModuleHandleW(NULL), s->t.unit, info->owner, font_proc, (uintptr_t)d) == IDOK;
    info->hook = hook;
    if (chosen) {
        const int style = style_of_font(&d->font);
        d->font.width = 0;
        if (d->points) d->font.height = -MulDiv(d->points, resolution(info->dc), 72);
        __builtin_memcpy(info->font, &d->font, FONT_PREFIX);
        if (!ansi) __builtin_memcpy(given, d->font.face, sizeof d->font.face);
        else if (!WideCharToMultiByte(0, 0, d->font.face, -1, given, FACE, NULL, NULL)) *given = 0;
        info->points = d->points * 10;
        if (info->flags & CF_EFFECTS) info->color = d->color;
        if (info->flags & CF_USESTYLE) give_style(info->style, style, ansi);
        info->type = (u16)(0x2000 | (style & 2 ? 0x100 : 0) | (style & 1 ? 0x200 : 0) | (style ? 0 : 0x400));
    }
    release(s);
    return chosen;
}
int WIN(ChooseFontW, 4) ChooseFontW(ChooseFontInfo *info) { return choose(info, 0); }
int WIN(ChooseFontA, 4) ChooseFontA(ChooseFontInfo *info) { return choose(info, 1); }
