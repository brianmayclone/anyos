// SPDX-License-Identifier: MIT
// Decode mapped DLGTEMPLATE / DLGTEMPLATEEX resources in the PE process.
// The native host owns widgets. Dialog callbacks run on the Windows stack.
#include "runtime.h"

typedef int(__stdcall *DialogProc)(u32, u32, u32, u32);
typedef struct {
    const u8 *p;
    u32 remaining;
    int bad;
} Reader;
typedef struct {
    const u16 *class_name, *title;
    u32 style, extended, id;
    int x, y, w, h;
} Item;
typedef struct {
    Item frame, items[128];
    u32 count, font;
} Template;
typedef struct {
    u32 hwnd, done;
    int result;
    DialogProc proc;
} Session;

extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall GetDpiForSystem(void);
int __stdcall SetWindowTextW(u32, const u16 *);
int __stdcall MulDiv(int, int, int);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

static void skip(Reader *r, u32 n) {
    if (r->bad || n > r->remaining) {
        r->bad = 1;
        return;
    }
    r->p += n;
    r->remaining -= n;
}
static u16 word(Reader *r) {
    const u8 *p = r->p;
    skip(r, 2);
    return r->bad ? 0 : p[0] | (p[1] << 8);
}
static u32 dword(Reader *r) {
    u32 lo = word(r);
    return lo | ((u32)word(r) << 16);
}
static const u16 *field(Reader *r) {
    const u16 *start = (const u16 *)r->p;
    u16 first = word(r);
    if (first == 0xffff)
        return PTR(word(r));
    if (first)
        while (word(r)) {
        }
    return start;
}
static void geometry(Reader *r, Item *i) {
    i->x = (int16_t)word(r);
    i->y = (int16_t)word(r);
    i->w = (int16_t)word(r);
    i->h = (int16_t)word(r);
    if (i->w < 0 || i->h < 0)
        r->bad = 1;
}
static int parse(Reader r, Template *t) {
    if (r.remaining < 18 || (U(r.p) & 1))
        return 0;
    static const u16 *const classes[] = {L"Button",  L"Edit",      L"Static",
                                         L"ListBox", L"ScrollBar", L"ComboBox"};
    Item *f = &t->frame;
    u32 first = dword(&r);
    int ex = first == 0xffff0001;
    if (ex) {
        skip(&r, 4); // help ID
        f->extended = dword(&r);
        f->style = dword(&r);
    } else {
        f->style = first;
        f->extended = dword(&r);
    }
    t->count = word(&r);
    if (t->count > 128)
        return 0;
    geometry(&r, f);
    const u16 *menu = field(&r);
    f->class_name = field(&r);
    f->title = field(&r);
    // Custom window classes and menus need their own dispatch.
    if (r.bad || U(menu) <= 65535 || *menu || U(f->class_name) <= 65535 || *f->class_name ||
        U(f->title) <= 65535)
        return 0;
    t->font = 8;
    if (f->style & 0x40) {
        t->font = word(&r);
        if (ex)
            skip(&r, 4); // weight, italic, charset
        field(&r);
    }
    if (t->font < 1 || t->font > 96 || !f->w || !f->h)
        return 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        skip(&r, (-U(r.p)) & 3);
        if (ex) {
            skip(&r, 4);
            i->extended = dword(&r);
            i->style = dword(&r);
        } else {
            i->style = dword(&r);
            i->extended = dword(&r);
        }
        geometry(&r, i);
        i->id = ex ? dword(&r) : word(&r);
        i->class_name = field(&r);
        if (U(i->class_name) <= 65535) {
            unsigned k = U(i->class_name) - 0x80;
            if (k >= 6)
                return 0;
            i->class_name = classes[k];
        }
        i->title = field(&r);
        if (U(i->title) <= 65535)
            return 0; // icon/bitmap resource
        u32 extra = word(&r);
        if (extra) {
            if (!ex && extra < 2)
                return 0;
            skip(&r, ex ? extra : extra - 2);
        }
        if (r.bad)
            return 0;
    }
    return !r.bad;
}

static Session *active;
static Session modeless;
static u32 class_atom;
static u32 class_icons[128];
extern void bind_class_icon(u32 window, u32 icon);
extern int icon_message(u32 window, u32 message, u32 kind, u32 icon);
static const u16 name[] = L"WXE32Dialog";
static int __stdcall forward(u32 hwnd, u32 message, u32 w, u32 l) {
    return active && active->hwnd == hwnd ? active->proc(hwnd, message, w, l) : 0;
}
// Marshal WNDCLASS[A/W] and WNDCLASSEX[A/W] into the existing WXE
// class service. The procedure always runs on the PE32 owner's stack.
static u16 register_class(const u32 *wc, int extended, int wide) {
    if (!wc || (extended && wc[0] != 48)) {
        SetLastError(87);
        return 0;
    }
    wc += extended;
    if (!wc[1] || !wc[9]) {
        SetLastError(87);
        return 0;
    }
    uint64_t native[10] = {0};
    native[0] = sizeof native | ((uint64_t)wc[0] << 32);
    native[1] = wc[1];
    native[8] = wc[9];
    u32 atom = wxe_call(wide ? 0x11b : 0x110, U(native), 0, 0, 0);
    if (!atom)
        SetLastError(1410);
    if (atom - 0xc000 < 128)
        class_icons[atom - 0xc000] = wc[5] ? wc[5] : (extended ? wc[10] : 0);
    return atom;
}
u16 WIN(RegisterClassExW, 4) RegisterClassExW(const u32 *wc) { return register_class(wc, 1, 1); }
u16 WIN(RegisterClassExA, 4) RegisterClassExA(const u32 *wc) { return register_class(wc, 1, 0); }
u16 WIN(RegisterClassW, 4) RegisterClassW(const u32 *wc) { return register_class(wc, 0, 1); }
u16 WIN(RegisterClassA, 4) RegisterClassA(const u32 *wc) { return register_class(wc, 0, 0); }

static DialogProc window_proc(u32 h) { return PTR(wxe_call(0x12d, h, 0, 0, 0)); }
static u32 create_window(int wide, u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx, u32 cy,
                         u32 parent, u32 menu, u32 instance, u32 arg) {
    u32 h =
        wxe_call12(wide ? 0x112 : 0x111, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
    if (!h) {
        SetLastError(1407);
        return 0;
    }
    uint64_t native[10];
    DialogProc proc = PTR(wxe_call(0x11c, h, U(native), 0, 0));
    WindowInfo binding = {U(proc), instance, parent, style & 0x40000000 ? menu : 0, style, ex, 0};
    if (!bind_window(h, binding)) {
        wxe_call(0x119, h, 0, 0, 0);
        return 0;
    }
    if (!proc) {
        if (style & 0x08000000)
            wxe_call(0x147, h, 0, 0, 0);
        if (!(style & 0x10000000))
            wxe_call(0x117, h, 0, 0, 0);
        return h; // native child control
    }
    u32 index = wxe_call(0x14f, h, 0, 0, 0) - 0xc000;
    if (index < 128)
        bind_class_icon(h, class_icons[index]);
    u32 info[12] = {(u32)native[0], (u32)native[1],         (u32)native[2], (u32)native[3],
                    (u32)native[4], (u32)(native[4] >> 32), (u32)native[5], (u32)(native[5] >> 32),
                    (u32)native[6], (u32)native[7],         (u32)native[8], (u32)native[9]};
    int accepted = proc(h, 0x81, 0, U(info));
    if (!accepted || proc(h, 1, 0, U(info)) == -1) {
        if (wxe_call(0x119, h, 0, 0, 0)) {
            if (accepted)
                proc(h, 2, 0, 0);
            proc(h, 0x82, 0, 0);
        }
        unbind_window(h);
        return 0;
    }
    return h;
}
u32 WIN(CreateWindowExW, 48) CreateWindowExW(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(1, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
u32 WIN(CreateWindowExA, 48) CreateWindowExA(u32 ex, u32 cls, u32 title, u32 style, u32 x, u32 y, u32 cx,
                                             u32 cy, u32 parent, u32 menu, u32 instance, u32 arg) {
    return create_window(0, ex, cls, title, style, x, y, cx, cy, parent, menu, instance, arg);
}
int __stdcall DestroyWindow(u32);
int WIN(DefWindowProcW, 16) DefWindowProcW(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x7f || msg == 0x80)
        return icon_message(h, msg, w, l);
    if (msg == 0x10)
        DestroyWindow(h);
    if (msg == 0x81 || msg == 0x84)
        return 1; // WM_NCCREATE, HTCLIENT
    return 0;
}
int WIN(DefWindowProcA, 16) DefWindowProcA(u32 h, u32 msg, u32 w, u32 l) {
    return DefWindowProcW(h, msg, w, l);
}

u32 WIN(GetDlgItem, 8) GetDlgItem(u32 hwnd, int id) { return wxe_call(0x127, hwnd, id, 0, 0); }
int WIN(SetDlgItemTextW, 12) SetDlgItemTextW(u32 hwnd, int id, const u16 *s) {
    u32 child = GetDlgItem(hwnd, id);
    return child && SetWindowTextW(child, s);
}
int WIN(GetWindowTextW, 12) GetWindowTextW(u32 hwnd, u16 *s, int cap) {
    return cap > 0 ? (int)wxe_call(0x122, hwnd, U(s), cap, 0) : 0;
}
u32 WIN(GetDlgItemTextW, 16) GetDlgItemTextW(u32 hwnd, int id, u16 *s, int cap) {
    return GetWindowTextW(GetDlgItem(hwnd, id), s, cap);
}
int WIN(EnableWindow, 8) EnableWindow(u32 hwnd, int value) { return wxe_call(0x147, hwnd, value, 0, 0); }
int WIN(IsWindowEnabled, 4) IsWindowEnabled(u32 hwnd) { return wxe_call(0x148, hwnd, 0, 0, 0); }
int WIN(ShowWindow, 8) ShowWindow(u32 hwnd, int show) { return wxe_call(0x117, hwnd, show, 0, 0); }
u32 WIN(SetFocus, 4) SetFocus(u32 hwnd) { return wxe_call(0x126, hwnd, 0, 0, 0); }
u32 WIN(GetParent, 4) GetParent(u32 hwnd) { return wxe_call(0x12c, hwnd, 0, 0, 0); }
int WIN(GetClientRect, 8) GetClientRect(u32 hwnd, void *rect) { return wxe_call(0x11d, hwnd, U(rect), 0, 0); }
int WIN(GetWindowRect, 8) GetWindowRect(u32 hwnd, void *rect) { return wxe_call(0x11e, hwnd, U(rect), 0, 0); }
// Logical fonts are PE-local objects. The host gets a bounded pixel
// height, never a LOGFONT pointer or an arbitrary widget ID.
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
enum { FONT_BASE = 0x5e000000 };
typedef struct {
    int height, width, escapement, orientation, weight;
    u8 italic, underline, strikeout, charset, output, clip, quality, pitch;
} FontAttributes;
typedef struct {
    FontAttributes attr;
    u16 face[32];
} LogicalFont;
_Static_assert(sizeof(FontAttributes) == 28 && sizeof(LogicalFont) == 92, "LOGFONTW layout");
static LogicalFont fonts[64];
static u32 font_ids[64], font_counter;
static struct {
    u32 hwnd, font;
} selected[128];
static const LogicalFont *font_object(u32 h) {
    unsigned i = h & 63;
    if ((h >> 24) != (FONT_BASE >> 24) || __atomic_load_n(font_ids + i, __ATOMIC_ACQUIRE) != h)
        return NULL;
    return &fonts[i];
}
// WXE's PE32 ANSI code page is UTF-8. Never leave a partial scalar at
// the end of the fixed-size byte field, even when the source has no NUL.
static int bounded_face(const char *text, int len) {
    if (len < 31)
        return len;
    int start = 30;
    while (start && (text[start] & 0xc0) == 0x80)
        start--;
    u8 c = text[start];
    int width = c < 0xc0 ? 1 : c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4;
    return start + width > 31 ? start : 31;
}
static u32 create_font(const FontAttributes *attr, const void *face, int wide) {
    LogicalFont value = {.attr = *attr};
    // LF_FACESIZE includes the terminator. Only convert at an ANSI boundary.
    if (face) {
        if (wide) {
            const u16 *name = face;
            for (int j = 0; j < 31 && name[j]; j++)
                value.face[j] = name[j];
            if ((value.face[30] & 0xfc00) == 0xd800)
                value.face[30] = 0;
        } else {
            const char *name = face;
            int len = 0;
            while (len < 31 && name[len])
                len++;
            len = bounded_face(name, len);
            if (len && !MultiByteToWideChar(0, 0, name, len, value.face, 31))
                return 0;
        }
    }
    for (unsigned i = 0; i < 64; i++) {
        u32 empty = 0;
        if (!__atomic_compare_exchange_n(font_ids + i, &empty, UINT32_MAX, 0, __ATOMIC_ACQUIRE,
                                         __ATOMIC_RELAXED))
            continue;
        u32 serial = __atomic_add_fetch(&font_counter, 1, __ATOMIC_RELAXED);
        u32 id = FONT_BASE | ((serial & 0x3ffff) << 6) | i;
        fonts[i] = value;
        __atomic_store_n(font_ids + i, id, __ATOMIC_RELEASE);
        return id;
    }
    SetLastError(8);
    return 0;
}
static u32 indirect_font(const void *font, int wide) {
    if (!font) {
        SetLastError(87);
        return 0;
    }
    FontAttributes attr;
    __builtin_memcpy(&attr, font, sizeof(attr));
    return create_font(&attr, (const u8 *)font + sizeof(attr), wide);
}
u32 WIN(CreateFontIndirectA, 4) CreateFontIndirectA(const void *font) { return indirect_font(font, 0); }
u32 WIN(CreateFontIndirectW, 4) CreateFontIndirectW(const void *font) { return indirect_font(font, 1); }
u32 WIN(CreateFontW, 56)
    CreateFontW(int height, int width, int escapement, int orientation, int weight, u32 italic, u32 underline,
                u32 strikeout, u32 charset, u32 output, u32 clip, u32 quality, u32 pitch, const u16 *face) {
    FontAttributes attr = {height,    width,   escapement, orientation, weight,  italic, underline,
                           strikeout, charset, output,     clip,        quality, pitch};
    return create_font(&attr, face, 1);
}
u32 WIN(CreateFontA, 56)
    CreateFontA(int height, int width, int escapement, int orientation, int weight, u32 italic, u32 underline,
                u32 strikeout, u32 charset, u32 output, u32 clip, u32 quality, u32 pitch, const char *face) {
    FontAttributes attr = {height,    width,   escapement, orientation, weight,  italic, underline,
                           strikeout, charset, output,     clip,        quality, pitch};
    return create_font(&attr, face, 0);
}
// A LOGBRUSH contains three DWORDs on PE32. Keep its original COLORREF
// (including palette selectors) until a DC resolves it to a display color.
enum { BRUSH_BASE = 0x5b000000 };
static u32 brushes[128], brush_ids[128], brush_counter;
static int brush(u32 h) {
    return (h >> 24) == (BRUSH_BASE >> 24) && __atomic_load_n(brush_ids + (h & 127), __ATOMIC_ACQUIRE) == h;
}
u32 WIN(CreateSolidBrush, 4) CreateSolidBrush(u32 color) {
    for (unsigned j = 0; j < 128; j++) {
        u32 empty = 0;
        if (!__atomic_compare_exchange_n(&brush_ids[j], &empty, UINT32_MAX, 0, __ATOMIC_ACQUIRE,
                                         __ATOMIC_RELAXED))
            continue;
        u32 serial = __atomic_add_fetch(&brush_counter, 1, __ATOMIC_RELAXED);
        u32 id = BRUSH_BASE | ((serial & 0x1ffff) << 7) | j;
        __atomic_store_n(brushes + j, color, __ATOMIC_RELAXED);
        __atomic_store_n(brush_ids + j, id, __ATOMIC_RELEASE);
        return id;
    }
    SetLastError(8);
    return 0;
}
static int get_brush(u32 h, int size, u8 *out) {
    if (!brush(h)) {
        SetLastError(6);
        return 0;
    }
    if (!out)
        return 12;
    if (size < 12) {
        SetLastError(122);
        return 0;
    }
    u32 value[3] = {0, __atomic_load_n(brushes + (h & 127), __ATOMIC_RELAXED), 0};
    if (!brush(h)) {
        SetLastError(6);
        return 0;
    }
    __builtin_memcpy(out, value, sizeof value);
    return 12;
}
static int get_object(u32 h, int size, u8 *out, int wide) {
    if ((h >> 24) == (BRUSH_BASE >> 24))
        return get_brush(h, size, out);
    const LogicalFont *font = font_object(h);
    if (!font) {
        SetLastError(6);
        return 0;
    }
    int bytes = wide ? sizeof(*font) : sizeof(font->attr) + 32;
    if (!out)
        return bytes;
    if (size < bytes) {
        SetLastError(122);
        return 0;
    }
    if (wide) {
        __builtin_memcpy(out, font, sizeof(*font));
    } else {
        char name[3 * 32];
        int n = WideCharToMultiByte(0, 0, font->face, -1, name, sizeof(name), NULL, NULL);
        if (!n)
            return 0;
        __builtin_memcpy(out, &font->attr, sizeof(font->attr));
        __builtin_memset(out + sizeof(font->attr), 0, 32);
        __builtin_memcpy(out + sizeof(font->attr), name, bounded_face(name, n - 1));
    }
    return bytes;
}
int WIN(GetObjectW, 12) GetObjectW(u32 h, int size, u8 *out) { return get_object(h, size, out, 1); }
int WIN(GetObjectA, 12) GetObjectA(u32 h, int size, u8 *out) { return get_object(h, size, out, 0); }
int WIN(DeleteObject, 4) DeleteObject(u32 h) {
    if ((h >> 24) == (BRUSH_BASE >> 24)) {
        if (__atomic_compare_exchange_n(brush_ids + (h & 127), &h, 0, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED))
            return 1;
        SetLastError(6);
        return 0;
    }
    if (!font_object(h)) {
        SetLastError(6);
        return 0;
    }
    for (unsigned i = 0; i < 128; i++)
        if (selected[i].font == h)
            return 0;
    return __atomic_compare_exchange_n(font_ids + (h & 63), &h, 0, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED);
}
static u32 font_message(u32 hwnd, u32 msg, u32 h) {
    unsigned slot = 128;
    for (unsigned i = 0; i < 128; i++) {
        if (selected[i].hwnd == hwnd) {
            slot = i;
            break;
        }
        if (!selected[i].hwnd && slot == 128)
            slot = i;
    }
    if (!hwnd || slot == 128)
        return 0;
    if (msg == 0x31)
        return selected[slot].font;
    int height = 13;
    if (h) {
        const LogicalFont *font = font_object(h);
        if (!font)
            return 0;
        int n = font->attr.height;
        if (n < -256 || n > 256)
            return 0;
        if (n)
            height = n < 0 ? -n : n;
    }
    if (wxe_call(0x149, hwnd, height, 0, 0)) {
        selected[slot].hwnd = h ? hwnd : 0;
        selected[slot].font = h;
    }
    return 0;
}
int WIN(SendMessageW, 16) SendMessageW(u32 hwnd, u32 msg, u32 w, u32 l) {
    if ((msg == 0x7f || msg == 0x80) && active && active->hwnd == hwnd)
        return icon_message(hwnd, msg, w, l);
    if (msg == 0x30 || msg == 0x31)
        return font_message(hwnd, msg, w);
    if (active && active->hwnd == hwnd && msg >= 0x400)
        return forward(hwnd, msg, w, l);
    DialogProc proc = window_proc(hwnd);
    if (proc && proc != forward)
        return proc(hwnd, msg, w, l);
    return wxe_call(0x12a, hwnd, msg, w, l);
}
int WIN(SendDlgItemMessageW, 20) SendDlgItemMessageW(u32 hwnd, int id, u32 msg, u32 w, u32 l) {
    return SendMessageW(GetDlgItem(hwnd, id), msg, w, l);
}
u32 WIN(IsDlgButtonChecked, 8) IsDlgButtonChecked(u32 hwnd, int id) {
    return SendDlgItemMessageW(hwnd, id, 0xf0, 0, 0);
}
int WIN(CheckDlgButton, 12) CheckDlgButton(u32 hwnd, int id, u32 state) {
    u32 child = GetDlgItem(hwnd, id);
    if (!child || state > 2)
        return 0;
    SendMessageW(child, 0xf1, state, 0);
    return IsDlgButtonChecked(hwnd, id) == state;
}
int WIN(EndDialog, 8) EndDialog(u32 hwnd, int result) {
    if (!active || active->hwnd != hwnd || active->done) {
        SetLastError(1400);
        return 0;
    }
    active->result = result;
    active->done = 1;
    return 1;
}

int __stdcall GetMessageW(u32 *, u32, u32, u32);
static int modal(Template *t, Session *s, u32 instance, u32 param) {
    // Default dialog units approximate the average advance and line height
    // of an 8pt system font. Scale once at the process's effective DPI.
    int dpi = GetDpiForSystem();
    int unit = MulDiv(t->font * 2, dpi ? dpi : 96, 96);
    Item *f = &t->frame;
    int width = MulDiv(f->w, unit, 8), height = MulDiv(f->h, unit, 8);
    if (width < 1 || height < 1 || width > 4096 || height > 4096)
        return -1;
    if (!class_atom) {
        uint64_t wc[10] = {0};
        wc[0] = sizeof wc;
        wc[1] = U(forward);
        wc[8] = U(name);
        class_atom = wxe_call(0x11b, U(wc), 0, 0, 0);
        if (!class_atom)
            return -1;
    }
    u32 window = wxe_call12(0x112, f->extended, class_atom, U(f->title), f->style, 0x80000000, 0x80000000,
                            width, height, 0, 0, instance, 0);
    if (!window)
        return -1;
    s->hwnd = window;
    WindowInfo binding = {U(forward), instance, 0, 0, f->style, f->extended, U(s->proc)};
    if (!bind_window(window, binding))
        return -1;
    bind_class_icon(window, 0);
    u32 focus = 0, def = 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        u32 child = create_window(1, i->extended, U(i->class_name), U(i->title), i->style | 0x40000000,
                                  MulDiv(i->x, unit, 8), MulDiv(i->y, unit, 8), MulDiv(i->w, unit, 8),
                                  MulDiv(i->h, unit, 8), window, i->id, instance, 0);
        if (!child)
            return -1;
        if ((i->style & 0x18010000) == 0x10010000 && !focus)
            focus = child;
        if ((i->style & 15) == 1 && (i->class_name[0] == 'B' || i->class_name[0] == 'b'))
            def = i->id;
    }
    active = s;
    if (forward(window, 0x110, focus, param) && focus && !s->done)
        SetFocus(focus);
    if (s == &modeless)
        return (int)window;
    while (!s->done) {
        // UpdateWindow may already have staged input in the thread queue.
        u32 msg[7];
        int rc = GetMessageW(msg, window, 0, 0);
        if (rc <= 0)
            return rc < 0 ? -1 : 2;
        u32 event = (u32)msg[1], w = (u32)msg[2], l = (u32)msg[3];
        if (event == 0x100 && (w == 0x1b || w == 13)) {
            event = 0x111;
            w = w == 0x1b ? 2 : (def ? def : 1);
            l = GetDlgItem(window, w);
            if ((l && !IsWindowEnabled(l)) || (!l && w != 2))
                continue;
        }
        int handled = forward(window, event, w, l);
        if (!handled && !s->done) {
            if (event == 0x10) {
                if (!forward(window, 0x111, 2, GetDlgItem(window, 2)) && !s->done)
                    EndDialog(window, 2);
            } else if (event == 0x111 && (w == 1 || w == 2))
                EndDialog(window, w);
        }
    }
    return s->result;
}

static void close_session(Session *s) {
    if (active == s) {
        forward(s->hwnd, 2, 0, 0);
        forward(s->hwnd, 0x82, 0, 0);
        active = NULL;
    }
    if (s->hwnd) {
        for (unsigned i = 0; i < 128; i++)
            selected[i].hwnd = selected[i].font = 0;
        unbind_window(s->hwnd);
        wxe_call(0x119, s->hwnd, 0, 0, 0);
        wxe_call(0x116, 0, 0, 0, 0);
        s->hwnd = 0;
    }
}

static int open_dialog(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param, int blocking) {
    if (!key || !proc) {
        SetLastError(87);
        return -1;
    }
    if (active || parent) {
        SetLastError(50);
        return -1;
    }
    u32 len = 0;
    u32 ptr = wxe_call(0x2a2, instance, 5, U(key), U(&len));
    if (!ptr || len > 1024 * 1024 || len > UINT32_MAX - ptr) {
        SetLastError(1814);
        return -1;
    }
    Template *t = malloc(sizeof *t);
    if (!t) {
        SetLastError(8);
        return -1;
    }
    Reader r = {PTR(ptr), len, 0};
    if (!parse(r, t)) {
        free(t);
        SetLastError(13);
        return -1;
    }
    Session local, *session = blocking ? &local : &modeless;
    *session = (Session){0, 0, -1, proc};
    int result = modal(t, session, instance, param);
    if (blocking || result == -1 || session->done)
        close_session(session);
    free(t);
    return result;
}

int WIN(DialogBoxParamW, 20)
    DialogBoxParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    return open_dialog(instance, key, parent, proc, param, 1);
}
u32 WIN(CreateDialogParamW, 20)
    CreateDialogParamW(u32 instance, const u16 *key, u32 parent, DialogProc proc, u32 param) {
    int result = open_dialog(instance, key, parent, proc, param, 0);
    return result == -1 ? 0 : modeless.hwnd;
}
int WIN(DestroyWindow, 4) DestroyWindow(u32 hwnd) {
    if (active == &modeless && modeless.hwnd == hwnd && !modeless.done) {
        modeless.done = 1;
        close_session(&modeless);
        return 1;
    }
    if (active && active->hwnd == hwnd)
        return 0;
    u32 result = wxe_call(0x119, hwnd, 0, 0, 0);
    if (result > 65535) {
        DialogProc proc = PTR(result);
        proc(hwnd, 2, 0, 0);
        proc(hwnd, 0x82, 0, 0);
    }
    if (result)
        unbind_window(hwnd);
    return result != 0;
}
int WIN(DispatchMessageW, 4) DispatchMessageW(const u32 *msg) {
    if (!msg)
        return 0;
    DialogProc proc = window_proc(msg[0]);
    return proc ? proc(msg[0], msg[1], msg[2], msg[3]) : 0;
}
int WIN(TranslateMessage, 4) TranslateMessage(const u32 *msg) {
    if (!msg || msg[1] != 0x100)
        return 0;
    uint64_t wide[6] = {msg[0], msg[1], msg[2], msg[3], 0, 0};
    return wxe_call(0x12e, U(wide), 0, 0, 0);
}

int WIN(SendMessageA, 16) SendMessageA(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0xc || msg == 0xd || msg == 0xe)
        return wxe_call(0x12b, h, msg, w, l);
    return SendMessageW(h, msg, w, l);
}
int WIN(GetMessageA, 16) GetMessageA(u32 *out, u32 hwnd, u32 low, u32 high) {
    return GetMessageW(out, hwnd, low, high);
}
int WIN(DispatchMessageA, 4) DispatchMessageA(const u32 *msg) { return DispatchMessageW(msg); }

// WXE's UI bridge pre-registers the progress, bar and extended combo
// classes at startup. InitCommonControls requests the legacy set without
// a result. The Ex variant must report unsupported class groups.
void WIN(InitCommonControls, 0) InitCommonControls(void) {}
int WIN(InitCommonControlsEx, 4) InitCommonControlsEx(const u32 *request) {
    if (!request || request[0] != 8) {
        SetLastError(87);
        return 0;
    }
    if (request[1] & ~(4u | 32u | 512u | 1024u | 16384u)) {
        SetLastError(50);
        return 0;
    }
    return 1;
}

// Both registrations use the session's USER atom table. WXE already
// provides per-user name interning, including stable IDs across processes.
u32 WIN(RegisterWindowMessageW, 4) RegisterWindowMessageW(const u16 *name) {
    return wxe_call(0x145, U(name), 0, 0, 0);
}
u32 WIN(RegisterWindowMessageA, 4) RegisterWindowMessageA(const char *name) {
    u16 text[256];
    return MultiByteToWideChar(0, 0, name, -1, text, 256) ? RegisterWindowMessageW(text) : 0;
}
u32 WIN(RegisterClipboardFormatW, 4) RegisterClipboardFormatW(const u16 *name) {
    return RegisterWindowMessageW(name);
}
u32 WIN(RegisterClipboardFormatA, 4) RegisterClipboardFormatA(const char *name) {
    return RegisterWindowMessageA(name);
}
int WIN(GetClipboardFormatNameW, 12) GetClipboardFormatNameW(u32 id, u16 *out, int n) {
    return wxe_call(0x146, id, U(out), n, 0);
}

// No input-method contexts are provisioned by WXE yet. Disabling them
// is idempotent for the current thread and for this process. Do not
// allow requests targeting an arbitrary anyOS thread.
int WIN(ImmDisableIME, 4) ImmDisableIME(u32 thread) {
    if (thread && thread != UINT32_MAX && thread != DWORD(teb() + 0x24)) {
        SetLastError(87);
        return 0;
    }
    return 1;
}
int WIN(UnregisterClassW, 8) UnregisterClassW(const u16 *key, u32 instance) {
    return wxe_call(0x14b, U(key), instance, 0, 0);
}
int WIN(UnregisterClassA, 8) UnregisterClassA(const char *key, u32 instance) {
    return wxe_call(0x14a, U(key), instance, 0, 0);
}
