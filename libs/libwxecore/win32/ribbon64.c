// SPDX-License-Identifier: MIT
// The Windows Ribbon framework (UIRibbonFramework) for PE32+. It reads the
// compiled markup of a program, shows its tabs, groups, buttons and the file
// menu, and tells the program which command was chosen. Galleries, spinners,
// combo boxes, contextual tabs and key tips are not drawn.
#include "dispatcher.h"
#include "automation.h"
typedef uint8_t u8;
typedef uintptr_t Hwnd;
typedef struct { int left, top, right, bottom; } Rect;
extern void *calloc(size_t, size_t);
extern void free(void *);
u16 RegisterClassExW(const void *);
Hwnd CreateWindowExW(u32, uintptr_t, const u16 *, u32, int, int, int, int, Hwnd, uintptr_t, uintptr_t, void *);
uintptr_t DefWindowProcW(Hwnd, u32, uintptr_t, uintptr_t);
uintptr_t CallWindowProcW(uintptr_t, Hwnd, u32, uintptr_t, uintptr_t);
int DestroyWindow(Hwnd);
int PostMessageW(Hwnd, u32, uintptr_t, uintptr_t);
int SetWindowPos(Hwnd, Hwnd, int, int, int, int, u32);
int GetClientRect(Hwnd, Rect *);
int ClientToScreen(Hwnd, int *);
int InvalidateRect(Hwnd, const Rect *, int);
uintptr_t SetWindowLongPtrW(Hwnd, int, uintptr_t);
uintptr_t GetWindowLongPtrW(Hwnd, int);
Hwnd SetCapture(Hwnd);
int ReleaseCapture(void);
int TrackMouseEvent(void *);
u32 GetDpiForWindow(Hwnd);
uintptr_t GetDC(Hwnd);
int ReleaseDC(Hwnd, uintptr_t);
uintptr_t BeginPaint(Hwnd, void *);
int EndPaint(Hwnd, const void *);
int FillRect(uintptr_t, const Rect *, uintptr_t);
int DrawTextW(uintptr_t, const u16 *, int, Rect *, u32);
uintptr_t CreateSolidBrush(u32);
uintptr_t CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int DeleteObject(uintptr_t);
int SetBkMode(uintptr_t, int);
u32 SetTextColor(uintptr_t, u32);
u32 GetSysColor(int);
int SetDIBitsToDevice(uintptr_t, int, int, u32, u32, int, int, u32, u32, const void *, const void *, u32);
uintptr_t LoadCursorW(uintptr_t, uintptr_t);
int LoadStringW(uintptr_t, u32, u16 *, int);
uintptr_t FindResourceW(uintptr_t, const u16 *, const u16 *);
uintptr_t LoadResource(uintptr_t, uintptr_t);
const void *LockResource(uintptr_t);
u32 SizeofResource(uintptr_t, uintptr_t);
int wxe_png(const u8 *, u32, u32, u32 *, u32 *, u32 **);
DISPATCH_IMPORT void OutputDebugStringA(const char *);

enum { NOT_IMPL = 0x80004001, NO_INTERFACE = 0x80004002, POINTER = 0x80004003, FAILED = 0x80004005, NOMEM = 0x8007000e,
       BAD_ARG = 0x80070057, NO_AGGREGATION = 0x80040110, NOT_FOUND = 0x80070490, NO_TYPE = 0x80070715 };
static const u32 id_unknown[4] = {0, 0, 0xc0, 0x46000000}, id_factory[4] = {1, 0, 0xc0, 0x46000000},
                 class_id[4] = {0x926749fa, 0x49872615, 0x3ec34588, 0x57b9f265},
                 id_framework[4] = {0xf4f0385d, 0x43a86872, 0x334c09ad, 0xc5f5b39c},
                 id_ribbon[4] = {0x803982ab, 0x4f7e370a, 0x8487e7a9, 0x266e6a03};
static int same(const void *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }
#define METHOD(object, index, ...) ((u32 (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])

typedef struct { u32 number; u16 a, b; u8 c[8]; u32 type; } Key;
_Static_assert(sizeof(Key) == 20, "PROPERTYKEY");
// The markup compiler numbers the properties in hexadecimal.
enum { ENABLED = 1, LABEL = 4, VIEWABLE = 0x1000 };
#define UI_KEY(n, vt) {n, 0x7363, 0x696e, {0x84, 0x41, 0x79, 0x8a, 0xcf, 0x5a, 0xeb, 0xb7}, vt}
static const Key key_enabled = UI_KEY(ENABLED, 11), key_label = UI_KEY(LABEL, 31);
typedef struct { u16 type, reserved[3]; union { short b; u32 u; u16 *text; void *p; uintptr_t raw; }; uint64_t more; } PropValue;

enum { UNKNOWN_KIND, GROUP, ACTION, ANCHOR };
enum { VIEW_CREATE, VIEW_DESTROY, VIEW_SIZE };
typedef struct {
    u32 width, height, *pixels;
} Image;
typedef struct {
    u32 id, kind, strings[9]; // indexed by property: 1 label, 7 key tip, 8 tool tip
    u32 images[2];            // resource numbers, 32 (type 6) and 16 pixels (type 5) at 96 dpi
    void *handler;
    int enabled;
    u16 label[80];
    Image pictures[2];
} Command;
enum { TABS = 32, GROUPS = 128, BUTTONS = 512 };
typedef struct { Command *command; u32 tab; Rect r; } Group;
typedef struct { Command *command; u32 group; Rect r; int line; } Button; // line: a separator above
typedef struct Framework {
    const void *const *table, *const *view;
    u32 refs;
    Hwnd frame, window, popup;
    uintptr_t frame_proc, module, font;
    void *app;
    Command *commands;
    u32 command_count, tab_count, group_count, button_count, menu_count;
    Command *menu, *tabs[TABS];
    Rect tab_place[TABS], file_place;
    Group groups[GROUPS];
    Button buttons[BUTTONS], entries[64];
    u32 tab;
    int dpi, hot, down, tracking; // 0 nothing, 1 file, 2.. tabs, 0x100.. buttons
    int popup_hot;
} Framework;
static const void *const framework_table[], *const ribbon_table[];

// Compiled markup. A header, the names of the size definitions, commands with
// their resources, the names of the commands and a tree of typed nodes.

typedef struct { const u8 *p; u32 size; } Markup;
static u32 at16(Markup m, u32 i) { return i + 2 <= m.size ? m.p[i] | m.p[i + 1] << 8 : 0; }
static u32 at32(Markup m, u32 i) { return i + 4 <= m.size ? at16(m, i) | at16(m, i + 2) << 16 : 0; }
static Command *find(Framework *f, u32 id) {
    for (u32 i = 0; i < f->command_count; ++i)
        if (f->commands[i].id == id) return &f->commands[i];
    return NULL;
}
static int node(Markup m, u32 i, u32 end) {
    return i + 8 <= end && m.p[i] == 0x16 && !m.p[i + 1] && m.p[i + 4] == 0x10 && at16(m, i + 5) >= 8 &&
           i + at16(m, i + 5) <= end;
}
// The reference to the command: key 0 with a value of one, two or four bytes.
static u32 node_command(Markup m, u32 i, u32 end) {
    for (i += 8; i + 5 <= end && !node(m, i, end); ++i)
        if (m.p[i] == 1 && m.p[i + 1] == 1 && !m.p[i + 2]) {
            u32 kind = m.p[i + 3];
            if (kind == 4) return m.p[i + 4];
            if (kind == 3) return at16(m, i + 4);
            if (kind == 2) return at32(m, i + 4);
        }
    return 0;
}
typedef struct { int menu, tab, group, fresh; } Place;
static void walk(Framework *f, Markup m, u32 i, Place at, u32 depth) {
    u32 end = i + at16(m, i + 5), type = at16(m, i + 2);
    Command *c = find(f, node_command(m, i, end));
    if (depth > 16) return;
    switch (type) {
    case 0x13: // application menu
        at.menu = 1;
        f->menu = c;
        if (c) c->kind = ANCHOR;
        break;
    case 0x1a: // tab
        if (!c || f->tab_count == TABS) return;
        c->kind = ANCHOR;
        at.tab = (int)f->tab_count;
        f->tabs[f->tab_count++] = c;
        break;
    case 0x07: // group
        if (at.tab < 0 || !c || f->group_count == GROUPS) break;
        c->kind = GROUP;
        at.group = (int)f->group_count;
        f->groups[f->group_count++] = (Group){.command = c, .tab = (u32)at.tab};
        break;
    case 0x18: at.fresh = 1; break; // menu group
    case 0x0f: { // button
        if (!c || c->id >= 0xfe80) break; // commands of the framework itself
        c->kind = ACTION;
        if (at.menu) {
            for (u32 k = 0; k < f->menu_count; ++k)
                if (f->entries[k].command == c) return;
            if (f->menu_count < 64) f->entries[f->menu_count++] = (Button){.command = c};
        } else if (at.group >= 0) {
            // Each size of a group lists its controls again.
            for (u32 k = 0; k < f->button_count; ++k)
                if (f->buttons[k].command == c && f->buttons[k].group == (u32)at.group) return;
            if (f->button_count < BUTTONS) f->buttons[f->button_count++] = (Button){.command = c, .group = (u32)at.group};
        }
        break;
    }
    }
    u32 entries = f->menu_count;
    for (u32 k = i + 8; k < end;) {
        if (node(m, k, end)) {
            walk(f, m, k, at, depth + 1);
            k += at16(m, k + 5);
            continue;
        }
        // Content that is stored behind the tree: a list at another place.
        u32 to = m.p[k] == 0x3e ? at32(m, k + 1) : 0;
        if (to >= end && to + 16 < m.size)
            for (u32 s = to; s < to + 4; ++s)
                if (m.p[s] == 0x18 && m.p[s + 1] == 1 && m.p[s + 2] == 0x3e && node(m, s + 5, m.size)) {
                    u32 n = at16(m, s + 3), p = s + 5;
                    for (; n && node(m, p, m.size); --n, p += at16(m, p + 5)) walk(f, m, p, at, depth + 1);
                    k += 4;
                    break;
                }
        ++k;
    }
    if (at.fresh && type == 0x18 && entries && f->menu_count > entries) f->entries[entries].line = 1;
}
static u32 load_markup(Framework *f, Markup m) {
    if (m.size < 32 || __builtin_memcmp(m.p + 9, "SCBin", 5) || at32(m, 14) > m.size) return FAILED;
    // 0x01, count, then for each name: 0x01, length, text.
    u32 names = m.p[24], i = 25;
    while (names--) i += 3 + at16(m, i + 1);
    if (i + 5 > m.size || m.p[i++] != 0x0f) return FAILED;
    u32 resources = at32(m, i), first = i + 4;
    if (resources > 4096) return FAILED;
    i = first;
    for (u32 n = 0; n < resources && i + 5 <= m.size; ++n) {
        u32 count = m.p[i + 4];
        for (i += 5; count-- && i + 5 <= m.size;) i += m.p[i] >= 3 && m.p[i] <= 6 ? 7 : 5;
    }
    // 0x10, size of the block, count, then: number, 0, type, 0x10, length, name.
    if (i + 9 > m.size || m.p[i] != 0x10) return FAILED;
    u32 total = at32(m, i + 5);
    if (!total || total > 4096) return FAILED;
    if (!(f->commands = calloc(total, sizeof *f->commands))) return NOMEM;
    for (i += 9; f->command_count < total && i + 10 <= m.size; i += 10 + at16(m, i + 8)) {
        Command *c = &f->commands[f->command_count++];
        c->id = at32(m, i);
        c->enabled = 1;
    }
    u32 k = first;
    for (u32 n = 0; n < resources && k + 5 <= m.size; ++n) {
        Command *c = find(f, at32(m, k));
        u32 count = m.p[k + 4], best[2] = {0};
        for (k += 5; count-- && k + 5 <= m.size;) {
            u32 kind = m.p[k], id = at32(m, k + 1), size = kind >= 3 && kind <= 6 ? 7 : 5;
            if (c && (kind == 5 || kind == 6)) {
                // Take the largest picture that the display asks for.
                u32 dpi = at16(m, k + 5), slot = kind == 5;
                if (!best[slot] || (dpi <= (u32)f->dpi && dpi > best[slot])) best[slot] = dpi, c->images[slot] = id;
            } else if (c && kind < 9 && size == 5) c->strings[kind] = id;
            k += size;
        }
    }
    for (; i + 8 <= m.size; ++i)
        if (node(m, i, m.size) && at16(m, i + 2) == 0x24) {
            walk(f, m, i, (Place){.tab = -1, .group = -1}, 0);
            break;
        }
    return f->tab_count || f->menu_count ? 0 : FAILED;
}

// Commands

static int refresh(Framework *f, Command *c) {
    if (!c->handler) return 0;
    PropValue now = {.type = 11, .b = c->enabled ? -1 : 0}, next = {0};
    int changed = 0;
    if ((int)METHOD(c->handler, 4, u32, const Key *, const void *, void *)(c->handler, c->id, &key_enabled, &now, &next) >= 0 &&
        next.type == 11 && c->enabled != (next.b != 0)) {
        c->enabled = next.b != 0;
        changed = 1;
    }
    now = (PropValue){.type = 31, .text = c->label};
    next = (PropValue){0};
    if ((int)METHOD(c->handler, 4, u32, const Key *, const void *, void *)(c->handler, c->id, &key_label, &now, &next) >= 0 &&
        next.type == 31 && next.text) {
        u32 n = 0;
        for (; n < 79 && next.text[n]; ++n) c->label[n] = next.text[n];
        c->label[n] = 0;
        extern __declspec(dllimport) void CoTaskMemFree(void *);
        CoTaskMemFree(next.text);
        changed = 1;
    }
    if (changed && f->window) InvalidateRect(f->window, NULL, 0);
    return changed;
}
static void execute(Framework *f, Command *c) {
    if (!c || !c->enabled || !c->handler) return;
    __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
    METHOD(c->handler, 3, u32, u32, const void *, const void *, void *)(c->handler, c->id, 0, NULL, NULL, NULL);
    METHOD(f, 2)(f);
}
static const Image *picture(Framework *f, Command *c, int small) {
    Image *i = &c->pictures[small];
    u32 id = c->images[small];
    if (!i->pixels && id) {
        c->images[small] = 0; // try once
        uintptr_t r = FindResourceW(f->module, (const u16 *)(uintptr_t)id, L"IMAGE");
        const u8 *data = r ? LockResource(LoadResource(f->module, r)) : NULL;
        if (data && wxe_png(data, SizeofResource(f->module, r), 256, &i->width, &i->height, &i->pixels)) i->pixels = NULL;
    }
    return i->pixels ? i : NULL;
}

// Drawing

static int scaled(Framework *f, int n) { return n * f->dpi / 96; }
static void fill(uintptr_t dc, Rect r, u32 color) {
    uintptr_t brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
static void frame_rect(uintptr_t dc, Rect r, u32 color) {
    fill(dc, (Rect){r.left, r.top, r.right, r.top + 1}, color);
    fill(dc, (Rect){r.left, r.bottom - 1, r.right, r.bottom}, color);
    fill(dc, (Rect){r.left, r.top, r.left + 1, r.bottom}, color);
    fill(dc, (Rect){r.right - 1, r.top, r.right, r.bottom}, color);
}
static u32 mix(u32 top, u32 under, u32 alpha) { return (top * alpha + under * (255 - alpha) + 127) / 255; }
static void draw_image(uintptr_t dc, const Image *i, int x, int y, u32 back, int enabled) {
    u32 count = i->width * i->height, *out = calloc(count, 4);
    if (!out) return;
    for (u32 k = 0; k < count; ++k) {
        u32 p = i->pixels[k], a = p >> 24, r = p >> 16 & 255, g = p >> 8 & 255, b = p & 255;
        if (!enabled) {
            r = g = b = (r * 77 + g * 151 + b * 28) >> 8;
            a = a * 2 / 5;
        }
        // Colour values of GDI keep red in the low byte.
        out[k] = mix(r, back & 255, a) << 16 | mix(g, back >> 8 & 255, a) << 8 | mix(b, back >> 16 & 255, a);
    }
    struct { u32 size; int w, h; u16 planes, bits; u32 rest[6]; } head = {40, (int)i->width, -(int)i->height, 1, 32, {0}};
    SetDIBitsToDevice(dc, x, y, i->width, i->height, 0, 0, 0, i->height, out, &head, 0);
    free(out);
}
static void draw_text(uintptr_t dc, const u16 *s, Rect r, u32 color, u32 flags) {
    SetTextColor(dc, color);
    DrawTextW(dc, s, -1, &r, flags);
}
enum { CENTER = 0x25, LEFT = 0x24, BLUE = 0xb06a19, BLUE_HOT = 0xc97f2a };
// The ribbon follows the colours of the desktop, light or dark.
static u32 blend(u32 over, u32 under, u32 alpha) {
    return mix(over & 255, under & 255, alpha) | mix(over >> 8 & 255, under >> 8 & 255, alpha) << 8 |
           mix(over >> 16 & 255, under >> 16 & 255, alpha) << 16;
}
#define BACK GetSysColor(15)  // COLOR_BTNFACE
#define PANEL GetSysColor(5)  // COLOR_WINDOW
#define TEXT GetSysColor(18)  // COLOR_BTNTEXT
#define LINE blend(TEXT, BACK, 38)
#define GREY blend(TEXT, BACK, 110)
#define HOVER blend(0xd77800, BACK, 45)
#define PRESS blend(0xd77800, BACK, 90)
#define EDGE blend(0xd77800, BACK, 130)
#define ACCENT blend(0xd77800, TEXT, 140)
static int text_width(uintptr_t dc, const u16 *s) {
    Rect r = {0};
    DrawTextW(dc, s, -1, &r, 0x420); // measure one line
    return r.right;
}
enum { STRIP = 25, BUTTON_HEIGHT = 66, GROUP_NAME = 18, HEIGHT = 25 + 4 + 66 + 18 + 2 };
static void layout(Framework *f) {
    uintptr_t dc = GetDC(f->window), old = SelectObject(dc, f->font);
    int x = 0, strip = scaled(f, STRIP);
    f->file_place = (Rect){0};
    if (f->menu_count) {
        int w = text_width(dc, f->menu && f->menu->label[0] ? f->menu->label : L"File") + scaled(f, 28);
        f->file_place = (Rect){0, 0, w, strip};
        x = w;
    }
    for (u32 i = 0; i < f->tab_count; ++i) {
        int w = text_width(dc, f->tabs[i]->label) + scaled(f, 26);
        f->tab_place[i] = (Rect){x, 0, x + w, strip + 1};
        x += w;
    }
    x = scaled(f, 2);
    int top = strip + scaled(f, 4), pad = scaled(f, 4);
    for (u32 g = 0; g < f->group_count; ++g) {
        Group *group = &f->groups[g];
        group->r = (Rect){0};
        if (group->tab != f->tab) continue;
        int start = x;
        x += pad;
        for (u32 b = 0; b < f->button_count; ++b) {
            if (f->buttons[b].group != g) continue;
            int w = text_width(dc, f->buttons[b].command->label) + scaled(f, 12), least = scaled(f, 46);
            if (w < least) w = least;
            f->buttons[b].r = (Rect){x, top, x + w, top + scaled(f, BUTTON_HEIGHT)};
            x += w;
        }
        int need = text_width(dc, group->command->label) + 2 * pad;
        x += pad;
        if (x - start < need) {
            // A long name of the group makes room on both sides.
            int shift = (need - (x - start)) / 2;
            for (u32 b = 0; b < f->button_count; ++b)
                if (f->buttons[b].group == g) f->buttons[b].r.left += shift, f->buttons[b].r.right += shift;
            x = start + need;
        }
        group->r = (Rect){start, strip, x, scaled(f, HEIGHT)};
    }
    SelectObject(dc, old);
    ReleaseDC(f->window, dc);
}
static void paint(Framework *f, Hwnd h) {
    u8 info[72];
    uintptr_t dc = BeginPaint(h, info), old = SelectObject(dc, f->font);
    Rect all;
    GetClientRect(h, &all);
    SetBkMode(dc, 1);
    int strip = scaled(f, STRIP);
    fill(dc, (Rect){0, 0, all.right, strip}, PANEL);
    fill(dc, (Rect){0, strip, all.right, all.bottom}, BACK);
    fill(dc, (Rect){0, strip, all.right, strip + 1}, LINE);
    fill(dc, (Rect){0, all.bottom - 1, all.right, all.bottom}, LINE);
    if (f->menu_count) {
        fill(dc, f->file_place, f->hot == 1 || f->popup ? BLUE_HOT : BLUE);
        draw_text(dc, f->menu && f->menu->label[0] ? f->menu->label : L"File", f->file_place, 0xffffff, CENTER);
    }
    for (u32 i = 0; i < f->tab_count; ++i) {
        Rect r = f->tab_place[i];
        if (i == f->tab) {
            fill(dc, r, BACK);
            fill(dc, (Rect){r.left, r.top, r.left + 1, r.bottom}, LINE);
            fill(dc, (Rect){r.right - 1, r.top, r.right, r.bottom}, LINE);
            fill(dc, (Rect){r.left, r.top, r.right, r.top + 1}, LINE);
        }
        draw_text(dc, f->tabs[i]->label, r, i == f->tab || f->hot == 2 + (int)i ? ACCENT : TEXT, CENTER);
    }
    for (u32 g = 0; g < f->group_count; ++g) {
        Rect r = f->groups[g].r;
        if (!r.right) continue;
        draw_text(dc, f->groups[g].command->label, (Rect){r.left, r.bottom - scaled(f, GROUP_NAME) - 1, r.right, r.bottom - 1},
                  GREY, CENTER);
        fill(dc, (Rect){r.right - 1, strip + scaled(f, 6), r.right, r.bottom - scaled(f, 6)}, LINE);
    }
    for (u32 b = 0; b < f->button_count; ++b) {
        Button *button = &f->buttons[b];
        if (f->groups[button->group].tab != f->tab) continue;
        Rect r = button->r;
        Command *c = button->command;
        int hot = f->hot == 0x100 + (int)b && c->enabled, down = hot && f->down == f->hot;
        u32 back = down ? PRESS : hot ? HOVER : BACK;
        if (hot) {
            fill(dc, r, back);
            frame_rect(dc, r, EDGE);
        }
        const Image *i = picture(f, c, 0);
        if (i) draw_image(dc, i, (r.left + r.right - (int)i->width) / 2, r.top + scaled(f, 5), back, c->enabled);
        draw_text(dc, c->label, (Rect){r.left, r.top + scaled(f, 40), r.right, r.bottom - scaled(f, 4)},
                  c->enabled ? TEXT : GREY, CENTER);
    }
    SelectObject(dc, old);
    EndPaint(h, info);
}

// The file menu

static void paint_menu(Framework *f, Hwnd h) {
    u8 info[72];
    uintptr_t dc = BeginPaint(h, info), old = SelectObject(dc, f->font);
    Rect all;
    GetClientRect(h, &all);
    SetBkMode(dc, 1);
    fill(dc, all, PANEL);
    frame_rect(dc, all, LINE);
    for (u32 i = 0; i < f->menu_count; ++i) {
        Button *e = &f->entries[i];
        Rect r = e->r;
        int hot = f->popup_hot == (int)i && e->command->enabled;
        if (e->line) fill(dc, (Rect){r.left + scaled(f, 34), r.top - scaled(f, 4), r.right - scaled(f, 6), r.top - scaled(f, 4) + 1}, LINE);
        if (hot) fill(dc, r, HOVER);
        const Image *p = picture(f, e->command, 1);
        if (p) draw_image(dc, p, r.left + scaled(f, 9), (r.top + r.bottom - (int)p->height) / 2, hot ? HOVER : PANEL,
                          e->command->enabled);
        r.left += scaled(f, 36);
        draw_text(dc, e->command->label, r, e->command->enabled ? TEXT : GREY, LEFT);
    }
    SelectObject(dc, old);
    EndPaint(h, info);
}
static void close_menu(Framework *f) {
    Hwnd h = f->popup;
    if (!h) return;
    f->popup = 0;
    ReleaseCapture();
    DestroyWindow(h);
    InvalidateRect(f->window, &f->file_place, 0);
}
static void open_menu(Framework *f) {
    uintptr_t dc = GetDC(f->window), old = SelectObject(dc, f->font);
    int w = scaled(f, 150), y = 3, row = scaled(f, 28);
    for (u32 i = 0; i < f->menu_count; ++i) {
        int need = text_width(dc, f->entries[i].command->label) + scaled(f, 64);
        if (need > w) w = need;
    }
    SelectObject(dc, old);
    ReleaseDC(f->window, dc);
    for (u32 i = 0; i < f->menu_count; ++i) {
        if (f->entries[i].line) y += scaled(f, 8);
        f->entries[i].r = (Rect){1, y, w - 1, y + row};
        y += row;
    }
    int at[2] = {0, f->file_place.bottom};
    ClientToScreen(f->window, at);
    f->popup_hot = -1;
    // WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP
    f->popup = CreateWindowExW(0x08000088, (uintptr_t)L"UIRibbonPopup", NULL, 0x80000000u, at[0], at[1], w, y + 3, f->frame,
                               0, 0, f);
    if (!f->popup) return;
    SetWindowPos(f->popup, 0, 0, 0, 0, 0, 0x57); // SWP_SHOWWINDOW without activation
    SetCapture(f->popup);
    InvalidateRect(f->window, &f->file_place, 0);
}
static int inside(Rect r, int x, int y) { return x >= r.left && x < r.right && y >= r.top && y < r.bottom; }
static Framework *owner(Hwnd h, u32 message, uintptr_t l) {
    if (message == 0x81) SetWindowLongPtrW(h, -21, *(uintptr_t *)l); // WM_NCCREATE
    return (Framework *)GetWindowLongPtrW(h, -21);
}
static uintptr_t popup_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    Framework *f = owner(h, message, l);
    int x = (short)l, y = (short)(l >> 16), hit = -1;
    if (!f || h != f->popup) return DefWindowProcW(h, message, w, l);
    if (message >= 0x200 && message <= 0x206)
        for (u32 i = 0; i < f->menu_count; ++i)
            if (inside(f->entries[i].r, x, y)) hit = (int)i;
    switch (message) {
    case 0x0f: paint_menu(f, h); return 0;
    case 0x14: return 1;
    case 0x21: return 3; // MA_NOACTIVATE
    case 0x200:
        if (hit != f->popup_hot) {
            f->popup_hot = hit;
            InvalidateRect(h, NULL, 0);
        }
        return 0;
    case 0x201: { // a press beside the menu closes it
        Rect all;
        GetClientRect(h, &all);
        if (!inside(all, x, y)) close_menu(f);
        return 0;
    }
    case 0x202:
        if (hit >= 0 && f->entries[hit].command->enabled) {
            Command *c = f->entries[hit].command;
            close_menu(f);
            execute(f, c);
        }
        return 0;
    case 0x215: if (l != h) close_menu(f); return 0; // WM_CAPTURECHANGED
    }
    return DefWindowProcW(h, message, w, l);
}

// The ribbon window

static int hit_test(Framework *f, int x, int y) {
    if (inside(f->file_place, x, y)) return 1;
    for (u32 i = 0; i < f->tab_count; ++i)
        if (inside(f->tab_place[i], x, y)) return 2 + (int)i;
    for (u32 b = 0; b < f->button_count; ++b)
        if (f->groups[f->buttons[b].group].tab == f->tab && inside(f->buttons[b].r, x, y)) return 0x100 + (int)b;
    return 0;
}
enum { REFRESH = 0x400 + 40 };
static uintptr_t ribbon_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    Framework *f = owner(h, message, l);
    if (!f) return DefWindowProcW(h, message, w, l);
    int x = (short)l, y = (short)(l >> 16), hit;
    switch (message) {
    case 0x0f: paint(f, h); return 0;
    case 0x14: return 1;
    case 0x21: return 3;
    case REFRESH:
        for (u32 i = 0; i < f->command_count; ++i)
            if (!w || f->commands[i].id == w) refresh(f, &f->commands[i]);
        return 0;
    case 0x200:
        if (!f->tracking) {
            struct { u32 size, flags; Hwnd h; u32 time; } t = {sizeof t, 2, h, 0};
            f->tracking = TrackMouseEvent(&t);
        }
        hit = hit_test(f, x, y);
        if (hit != f->hot) {
            f->hot = hit;
            InvalidateRect(h, NULL, 0);
        }
        return 0;
    case 0x2a3: // WM_MOUSELEAVE
        f->tracking = f->hot = 0;
        InvalidateRect(h, NULL, 0);
        return 0;
    case 0x201: case 0x203:
        hit = f->hot = hit_test(f, x, y);
        if (hit == 1) {
            open_menu(f);
            return 0;
        }
        if (hit >= 2 && hit < 0x100) {
            f->tab = (u32)hit - 2;
            layout(f);
        }
        f->down = hit;
        SetCapture(h);
        InvalidateRect(h, NULL, 0);
        return 0;
    case 0x202: {
        int down = f->down;
        f->down = 0;
        if (down) ReleaseCapture();
        InvalidateRect(h, NULL, 0);
        if (down >= 0x100 && hit_test(f, x, y) == down) execute(f, f->buttons[down - 0x100].command);
        return 0;
    }
    }
    return DefWindowProcW(h, message, w, l);
}
static Framework *active[32];
static uintptr_t frame_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    Framework *f = NULL;
    for (u32 i = 0; i < 32; ++i)
        if (active[i] && active[i]->frame == h) f = active[i];
    if (!f) return DefWindowProcW(h, message, w, l);
    uintptr_t next = f->frame_proc;
    if (message == 5 && w != 1 && f->window) SetWindowPos(f->window, 0, 0, 0, (int)(l & 0xffff), scaled(f, HEIGHT), 0x14);
    if (message == 6 && !(w & 0xffff)) close_menu(f); // WM_ACTIVATE, inactive
    return CallWindowProcW(next, h, message, w, l);
}
static int register_windows(void) {
    static int ready;
    if (__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) return 1;
    struct {
        u32 size, style;
        uintptr_t (*proc)(Hwnd, u32, uintptr_t, uintptr_t);
        int extra[2];
        uintptr_t instance, icon, cursor, background;
        const u16 *menu, *name;
        uintptr_t small;
    } c = {sizeof c, 0, ribbon_proc, {0}, 0, 0, LoadCursorW(0, 32512), 0, NULL, L"UIRibbonWorkPane", 0};
    int ok = RegisterClassExW(&c) != 0;
    c.proc = popup_proc;
    c.name = L"UIRibbonPopup";
    ok &= RegisterClassExW(&c) != 0;
    if (ok) __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    return ok || __atomic_load_n(&ready, __ATOMIC_ACQUIRE);
}

// IUIFramework and IUIRibbon

static Framework *whole(void *view) { return (Framework *)((u8 *)view - offsetof(Framework, view)); }
static u32 framework_query(Framework *f, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (same(iid, id_unknown) || same(iid, id_framework)) *out = f;
    else return NO_INTERFACE;
    __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
    return 0;
}
static u32 framework_add(Framework *f) { return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED); }
static void view_changed(Framework *f, u32 verb) {
    if (f->app) METHOD(f->app, 3, u32, u32, void *, u32, int)(f->app, 0, 1, &f->view, verb, 0);
}
static u32 framework_destroy(Framework *f) {
    void *app = f->app;
    if (!app) return 0;
    close_menu(f);
    if (f->window) {
        view_changed(f, VIEW_DESTROY);
        DestroyWindow(f->window);
        f->window = 0;
    }
    for (u32 i = 0; i < f->command_count; ++i) {
        Command *c = &f->commands[i];
        if (c->handler) {
            METHOD(app, 5, u32, u32, void *)(app, c->id, c->kind, c->handler);
            METHOD(c->handler, 2)(c->handler);
        }
        free(c->pictures[0].pixels);
        free(c->pictures[1].pixels);
    }
    free(f->commands);
    f->commands = NULL;
    f->command_count = f->tab_count = f->group_count = f->button_count = f->menu_count = 0;
    // Later subclasses may sit above this one. It then only passes on.
    if (GetWindowLongPtrW(f->frame, -4) == (uintptr_t)frame_proc) {
        SetWindowLongPtrW(f->frame, -4, f->frame_proc);
        for (u32 i = 0; i < 32; ++i)
            if (active[i] == f) active[i] = NULL;
    }
    if (f->font) DeleteObject(f->font);
    f->font = 0;
    f->app = NULL;
    METHOD(app, 2)(app);
    return 0;
}
static u32 framework_release(Framework *f) {
    u32 n = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    f->refs = 1; // calls of the program during the end
    framework_destroy(f);
    for (u32 i = 0; i < 32; ++i)
        if (active[i] == f) return 0; // still below another subclass
    free(f);
    return 0;
}
static u32 initialize(Framework *f, Hwnd frame, void *app) {
    if (!frame || !app) return BAD_ARG;
    if (f->app) return FAILED;
    u32 slot = 0;
    while (slot < 32 && active[slot]) ++slot;
    if (slot == 32) return NOMEM;
    f->frame = frame;
    f->app = app;
    METHOD(app, 1)(app);
    f->dpi = (int)GetDpiForWindow(frame);
    if (f->dpi < 96) f->dpi = 96;
    f->font = CreateFontW(-scaled(f, 12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    active[slot] = f;
    f->frame_proc = SetWindowLongPtrW(frame, -4, (uintptr_t)frame_proc);
    return 0;
}
static u32 load_ui(Framework *f, uintptr_t module, const u16 *name) {
    if (!f->app) return FAILED;
    if (!name || f->window) return BAD_ARG;
    f->module = module;
    uintptr_t r = FindResourceW(module, name, L"UIFILE");
    Markup m = {r ? LockResource(LoadResource(module, r)) : NULL, r ? SizeofResource(module, r) : 0};
    if (!m.p) return NO_TYPE;
    u32 hr = load_markup(f, m);
    if (hr) {
        OutputDebugStringA("wxe ribbon: the markup cannot be read\n");
        return hr;
    }
    for (u32 i = 0; i < f->command_count; ++i) {
        Command *c = &f->commands[i];
        if (c->strings[1]) LoadStringW(module, c->strings[1], c->label, 80);
        if (c->id >= 0xfe80) continue;
        METHOD(f->app, 4, u32, u32, void **)(f->app, c->id, c->kind, &c->handler);
    }
    Rect all = {0};
    GetClientRect(f->frame, &all);
    if (register_windows())
        f->window = CreateWindowExW(0, (uintptr_t)L"UIRibbonWorkPane", L"Ribbon", 0x56000000, 0, 0, all.right,
                                    scaled(f, HEIGHT), f->frame, 0, 0, f);
    if (!f->window) return FAILED;
    for (u32 i = 0; i < f->command_count; ++i) refresh(f, &f->commands[i]);
    layout(f);
    view_changed(f, VIEW_CREATE);
    view_changed(f, VIEW_SIZE);
    return 0;
}
static u32 get_view(Framework *f, u32 id, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (id || !f->window) return BAD_ARG; // only the ribbon itself, no context popups
    return METHOD(&f->view, 0, const void *, void **)(&f->view, iid, out);
}
static u32 get_property(Framework *f, u32 id, const Key *key, PropValue *out) {
    Command *c = find(f, id);
    if (!key || !out) return POINTER;
    *out = (PropValue){0};
    if (!c) return NOT_FOUND;
    if (key->number != ENABLED || key->type != 11) return NOT_IMPL;
    out->type = 11;
    out->b = c->enabled ? -1 : 0;
    return 0;
}
static u32 set_property(Framework *f, u32 id, const Key *key, const PropValue *value) {
    Command *c = find(f, id);
    if (!key || !value) return POINTER;
    if (!c) return NOT_FOUND;
    if (key->number != ENABLED || key->type != 11) return NOT_IMPL;
    if (value->type != 11) return BAD_ARG;
    c->enabled = value->b != 0;
    if (f->window) InvalidateRect(f->window, NULL, 0);
    return 0;
}
static u32 invalidate(Framework *f, u32 id, u32 flags, const Key *key) {
    (void)flags, (void)key;
    if (id && !find(f, id)) return NOT_FOUND;
    if (f->window) PostMessageW(f->window, REFRESH, id, 0);
    return 0;
}
static u32 flush(Framework *f) {
    for (u32 i = 0; i < f->command_count; ++i) refresh(f, &f->commands[i]);
    return 0;
}
static u32 set_modes(Framework *f, int modes) { return (void)f, modes == 1 ? 0 : NOT_IMPL; }
static const void *const framework_table[] = {framework_query, framework_add, framework_release, initialize,
                                              framework_destroy, load_ui, get_view, get_property, set_property,
                                              invalidate, flush, set_modes};

static u32 view_query(void *view, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, id_unknown) && !same(iid, id_ribbon)) return NO_INTERFACE;
    *out = view;
    framework_add(whole(view));
    return 0;
}
static u32 view_add(void *view) { return framework_add(whole(view)); }
static u32 view_release(void *view) { return framework_release(whole(view)); }
static u32 view_height(void *view, u32 *out) {
    if (!out) return POINTER;
    Framework *f = whole(view);
    *out = f->window ? (u32)scaled(f, HEIGHT) : 0;
    return f->window ? 0 : FAILED;
}
// The quick access toolbar and the minimized state are not kept.
static u32 view_settings(void *view, void *stream) { return (void)view, stream ? 0 : POINTER; }
static const void *const ribbon_table[] = {view_query, view_add, view_release, view_height, view_settings, view_settings};

static u32 factory_query(void *f, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = iid && (same(iid, id_unknown) || same(iid, id_factory)) ? f : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 factory_ref(void *f) { return (void)f, 1; }
static u32 factory_create(void *self, void *outer, const void *iid, void **out) {
    (void)self;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    Framework *f = calloc(1, sizeof *f);
    if (!f) return NOMEM;
    f->table = framework_table;
    f->view = ribbon_table;
    f->refs = 1;
    u32 hr = framework_query(f, iid, out);
    framework_release(f);
    return hr;
}
static u32 factory_lock(void *f, int on) { return (void)f, (void)on, 0; }
static const void *const factory_table[] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
static const void *const *const factory = factory_table;
int wxe_ribbon_class(const void *id) { return same(id, class_id); }
u32 wxe_ribbon_factory(const void *iid, void **out) { return factory_query((void *)&factory, iid, out); }
