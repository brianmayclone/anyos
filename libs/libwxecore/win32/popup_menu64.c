// SPDX-License-Identifier: MIT
// TrackPopupMenuEx for PE32 and PE32+: each open menu is a window of its own, and one
// loop serves the whole chain until a command is chosen or the focus leaves.
#include "dispatcher.h"
typedef uint8_t u8;
typedef uintptr_t Hwnd;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
typedef struct { Hwnd window; u32 message; uintptr_t w, l; u32 time; Point at; } Message;
typedef struct { uintptr_t dc; int erase; Rect area; u8 rest[40]; } Paint;
typedef struct { u32 size; Rect monitor, work; u32 flags; } Monitor;
typedef struct { u32 size, style; uintptr_t (__stdcall *proc)(Hwnd, u32, uintptr_t, uintptr_t); int extra, window_extra; uintptr_t instance, icon, cursor, back;
                 const u16 *menu, *name; uintptr_t small; } Class;
typedef struct { u32 kind, control, id, width, height; uintptr_t data; } Measure;
typedef struct { u32 kind, control, id, action, state; Hwnd menu; uintptr_t dc; Rect at; uintptr_t data; } Draw;
#ifdef _M_IX86
_Static_assert(sizeof(Message) == 28 && sizeof(Paint) == 64 && sizeof(Class) == 48 && sizeof(Measure) == 24 &&
               sizeof(Draw) == 48, "Win32 layouts");
#define SetWindowLongPtrW SetWindowLongW
#define GetWindowLongPtrW GetWindowLongW
#else
_Static_assert(sizeof(Message) == 48 && sizeof(Paint) == 72 && sizeof(Class) == 80 && sizeof(Measure) == 32 &&
               sizeof(Draw) == 64, "Win64 layouts");
#endif
#include "menu_item64.h"
extern void *calloc(size_t, size_t);
extern void free(void *);
u16 __stdcall RegisterClassExW(const void *);
Hwnd __stdcall CreateWindowExW(u32, uintptr_t, const u16 *, u32, int, int, int, int, Hwnd, uintptr_t, uintptr_t, void *);
uintptr_t __stdcall DefWindowProcW(Hwnd, u32, uintptr_t, uintptr_t);
int __stdcall DestroyWindow(Hwnd);
int __stdcall IsWindow(Hwnd);
int __stdcall IsMenu(uintptr_t);
int __stdcall ShowWindow(Hwnd, int);
DISPATCH_IMPORT Hwnd __stdcall GetForegroundWindow(void);
int __stdcall SetForegroundWindow(Hwnd);
int __stdcall GetWindowRect(Hwnd, Rect *);
int __stdcall InvalidateRect(Hwnd, const Rect *, int);
uintptr_t __stdcall SendMessageW(Hwnd, u32, uintptr_t, uintptr_t);
int __stdcall PostMessageW(Hwnd, u32, uintptr_t, uintptr_t);
int __stdcall GetMessageW(Message *, Hwnd, u32, u32);
int __stdcall TranslateMessage(const Message *);
intptr_t __stdcall DispatchMessageW(const Message *);
void __stdcall PostQuitMessage(int);
uintptr_t __stdcall SetTimer(Hwnd, uintptr_t, u32, void *);
int __stdcall KillTimer(Hwnd, uintptr_t);
uintptr_t __stdcall SetWindowLongPtrW(Hwnd, int, uintptr_t);
uintptr_t __stdcall GetWindowLongPtrW(Hwnd, int);
uintptr_t __stdcall MonitorFromPoint(Point, u32);
int __stdcall GetMonitorInfoW(uintptr_t, Monitor *);
uintptr_t __stdcall GetDC(Hwnd);
int __stdcall ReleaseDC(Hwnd, uintptr_t);
uintptr_t __stdcall BeginPaint(Hwnd, Paint *);
int __stdcall EndPaint(Hwnd, const Paint *);
int __stdcall DrawTextW(uintptr_t, const u16 *, int, Rect *, u32);
int __stdcall FillRect(uintptr_t, const Rect *, uintptr_t);
uintptr_t __stdcall CreateSolidBrush(u32);
uintptr_t __stdcall CreatePen(int, int, u32);
int __stdcall Polyline(uintptr_t, const Point *, int);
int __stdcall Ellipse(uintptr_t, int, int, int, int);
u32 __stdcall SetTextColor(uintptr_t, u32);
int __stdcall SetBkMode(uintptr_t, int);
DISPATCH_IMPORT u32 __stdcall GetSysColor(int);
uintptr_t __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall DeleteObject(uintptr_t);
uintptr_t __stdcall LoadCursorW(uintptr_t, uintptr_t);
int __stdcall GetCursorPos(Point *);
u32 __stdcall GetDpiForWindow(Hwnd);

enum { SEPARATOR = 0x800, OWNER_DRAWN = 0x100, RADIO = 0x200, DISABLED = 3, CHECKED = 8 };
enum { CENTER = 4, RIGHT = 8, MIDDLE = 0x10, BOTTOM = 0x20, QUIET = 0x80, RETURN = 0x100 };
enum { EDGE = 5, LINE = 26, GAP = 9, LEFT = 30, SIDE = 26 }; // at 96 dpi, see px
enum { LEVELS = 12, ITEMS = 400, WATCH = 1, OPEN = 2, SCROLL = 3 };
typedef struct { MenuItem item; int top, height; } Row;
typedef struct Level {
    Hwnd window;
    uintptr_t menu;
    int count, selected, width, height;
    int scrolling;     // the mouse rests on an arrow
    int whole, hidden; // height of all rows, and how much of it is above the window
    Row *rows;
} Level;
typedef struct {
    Hwnd owner;
    u32 flags, thread, chosen;
    int depth, done; // 1 dismissed, 2 chosen
    int seen;        // was in front
    uintptr_t font;
    int dpi; // of the owner, which gets its menus as large as its own window
    Level levels[LEVELS];
} Track;
static Track *tracking;
static u32 tracking_lock;
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);

static int px(const Track *t, int size) { return (size * t->dpi + 48) / 96; }
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int usable(const Row *r) { return !(r->item.type & SEPARATOR) && !(r->item.state & DISABLED); }
static uintptr_t tell(Track *t, u32 message, uintptr_t w, uintptr_t l) {
    return t->flags & QUIET ? 0 : SendMessageW(t->owner, message, w, l);
}
static void close_from(Track *t, int depth) {
    while (t->depth > depth) {
        Level *l = &t->levels[--t->depth];
        if (IsWindow(l->window)) {
            SetWindowLongPtrW(l->window, -21, 0);
            DestroyWindow(l->window);
        }
        tell(t, 0x125, l->menu, 0); // WM_UNINITMENUPOPUP
        free(l->rows);
        *l = (Level){0};
    }
}
static void measure(Track *t, Level *l) {
    uintptr_t dc = GetDC(0), old = SelectObject(dc, t->font);
    int text = px(t, 60), keys = 0, y = px(t, EDGE);
    for (int i = 0; i < l->count; ++i) {
        Row *r = &l->rows[i];
        r->top = y;
        r->height = px(t, r->item.type & SEPARATOR ? GAP : LINE);
        if (r->item.type & OWNER_DRAWN) {
            Measure m = {1, 0, r->item.id, 0, (u32)r->height, r->item.data};
            SendMessageW(t->owner, 0x2c, 0, (uintptr_t)&m); // WM_MEASUREITEM
            if (m.height && m.height < 1000) r->height = (int)m.height;
            if ((int)m.width > text && m.width < 2000) text = (int)m.width;
        } else if (!(r->item.type & SEPARATOR)) {
            u32 tab = 0;
            while (r->item.text[tab] && r->item.text[tab] != '\t') ++tab;
            Rect a = {0}, b = {0};
            DrawTextW(dc, r->item.text, (int)tab, &a, 0x420); // CALCRECT, one line
            if (r->item.text[tab]) DrawTextW(dc, r->item.text + tab + 1, -1, &b, 0xc20);
            if (a.right > text) text = a.right;
            if (b.right > keys) keys = b.right;
        }
        y += r->height;
    }
    SelectObject(dc, old);
    ReleaseDC(0, dc);
    l->width = px(t, LEFT + SIDE) + text + (keys ? keys + px(t, 24) : 0);
    l->height = l->whole = y + px(t, EDGE);
}
// A menu that is higher than the screen moves below an arrow at each end.
static int strip(const Track *t) { return px(t, 16); }
static int more_above(const Level *l) { return l->hidden > 0; }
static int more_below(const Level *l) { return l->hidden + l->height < l->whole; }
static int on_strip(const Track *t, const Level *l, int y) {
    return more_above(l) && y < strip(t) ? -1 : more_below(l) && y >= l->height - strip(t) ? 1 : 0;
}
static int scroll(Level *l, int by) {
    int last = l->whole - l->height, to = l->hidden + by;
    to = to > last ? last : to;
    to = to < 0 ? 0 : to;
    if (to == l->hidden) return 0;
    for (int i = 0; i < l->count; ++i) l->rows[i].top -= to - l->hidden;
    l->hidden = to;
    InvalidateRect(l->window, NULL, 0);
    return 1;
}
// A row that an arrow covers in part is neither shown nor chosen.
static int in_view(const Track *t, const Level *l, int i) {
    const Row *r = &l->rows[i];
    return (!more_above(l) || r->top >= strip(t)) && (!more_below(l) || r->top + r->height <= l->height - strip(t));
}
static void show_row(const Track *t, Level *l, int i) {
    const Row *r = &l->rows[i];
    int low = r->top - strip(t), high = r->top + r->height + strip(t);
    if (low < 0) scroll(l, low);
    else if (high > l->height) scroll(l, high - l->height);
}
static void mark(const Track *t, uintptr_t dc, u32 color, const Point *p, int n) {
    uintptr_t pen = CreatePen(0, px(t, 2), color), old = SelectObject(dc, pen);
    Polyline(dc, p, n);
    SelectObject(dc, old);
    DeleteObject(pen);
}
static void fill(uintptr_t dc, Rect r, u32 color) {
    uintptr_t brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
// Lines keep close to the background of the menu, light or dark.
static u32 quiet(void) {
    u32 back = GetSysColor(4), text = GetSysColor(7), out = 0;
    for (int i = 0; i < 24; i += 8) out |= ((back >> i & 255) * 4 + (text >> i & 255)) / 5 << i;
    return out;
}
static void draw_row(Track *t, Level *l, uintptr_t dc, int i) {
    const Row *r = &l->rows[i];
    const int edge = px(t, EDGE), inset = px(t, EDGE + 6), arm = px(t, 4);
    Rect at = {edge, r->top, l->width - edge, r->top + r->height};
    int hot = i == l->selected && usable(r), middle = r->top + r->height / 2;
    if (r->item.type & OWNER_DRAWN) {
        Draw d = {1, 0, r->item.id, 1, (u32)((i == l->selected) | (r->item.state & DISABLED ? 6 : 0) | (r->item.state & CHECKED)),
                  l->menu, dc, at, r->item.data};
        SendMessageW(t->owner, 0x2b, 0, (uintptr_t)&d); // WM_DRAWITEM
        return;
    }
    if (r->item.type & SEPARATOR) {
        fill(dc, (Rect){inset, middle, l->width - inset, middle + px(t, 1)}, quiet());
        return;
    }
    if (hot) fill(dc, at, GetSysColor(13));
    u32 color = GetSysColor(hot ? 14 : usable(r) ? 7 : 17);
    SetTextColor(dc, color);
    if (r->item.state & CHECKED) {
        if (r->item.type & RADIO) {
            uintptr_t brush = CreateSolidBrush(color), old = SelectObject(dc, brush);
            Ellipse(dc, px(t, 14), middle - px(t, 3), px(t, 21), middle + arm);
            SelectObject(dc, old);
            DeleteObject(brush);
        } else mark(t, dc, color, (Point[]){{px(t, 12), middle}, {px(t, 16), middle + arm}, {px(t, 23), middle - arm}}, 3);
    }
    if (r->item.submenu) {
        int x = l->width - px(t, 18);
        mark(t, dc, color, (Point[]){{x, middle - arm}, {x + arm, middle}, {x, middle + arm}}, 3);
    }
    u32 tab = 0;
    while (r->item.text[tab] && r->item.text[tab] != '\t') ++tab;
    at.left = px(t, LEFT);
    at.right = l->width - px(t, SIDE);
    DrawTextW(dc, r->item.text, (int)tab, &at, 0x24); // one line, centered in height
    if (r->item.text[tab]) DrawTextW(dc, r->item.text + tab + 1, -1, &at, 0x826);
}
static void draw_strips(Track *t, const Level *l, uintptr_t dc) {
    const int arm = px(t, 4), x = l->width / 2, high = strip(t);
    for (int below = 0; below < 2; ++below) {
        if (!(below ? more_below(l) : more_above(l))) continue;
        int top = below ? l->height - high : 1, y = top + high / 2, tip = below ? arm / 2 : -arm / 2;
        fill(dc, (Rect){1, top, l->width - 1, below ? l->height - 1 : high}, GetSysColor(4));
        mark(t, dc, GetSysColor(7), (Point[]){{x - arm, y - tip}, {x, y + tip}, {x + arm, y - tip}}, 3);
    }
}
static int row_at(const Track *t, const Level *l, int y) {
    if (y < 0 || y >= l->height || on_strip(t, l, y)) return -1;
    for (int i = 0; i < l->count; ++i)
        if (y >= l->rows[i].top && y < l->rows[i].top + l->rows[i].height) return in_view(t, l, i) ? i : -1;
    return -1;
}
static void select_row(Track *t, Level *l, int i) {
    if (l->selected == i) return;
    l->selected = i;
    InvalidateRect(l->window, NULL, 0);
    const MenuItem *m = i < 0 ? NULL : &l->rows[i].item;
    u32 state = !m ? 0 : (m->state & (DISABLED | CHECKED)) | (m->submenu ? 0x10 : 0) | (m->type & (SEPARATOR | OWNER_DRAWN)) | 0x80;
    tell(t, 0x11f, !m ? 0xffff0000u : (m->submenu ? (u32)i : m->id & 0xffff) | state << 16, m ? l->menu : 0); // WM_MENUSELECT
}
// After the wheel another row is under the mouse, or none.
static void select_at(Track *t, Level *l, Point at) {
    Rect place;
    GetWindowRect(l->window, &place);
    select_row(t, l, at.x < place.left || at.x >= place.right ? -1 : row_at(t, l, at.y - place.top));
}
static Level *open_level(Track *t, uintptr_t menu, u32 index, Point at, const Rect *beside);
static void open_selected(Track *t, Level *l, int by_key) {
    int depth = (int)(l - t->levels) + 1;
    const Row *r = l->selected < 0 ? NULL : &l->rows[l->selected];
    if (t->depth > depth && r && t->levels[depth].menu == r->item.submenu) return;
    close_from(t, depth);
    if (!r || !r->item.submenu || !usable(r)) return;
    Rect w;
    GetWindowRect(l->window, &w);
    Rect side = {w.left, w.top, w.right, w.bottom};
    Level *next = open_level(t, r->item.submenu, (u32)l->selected, (Point){w.right - 3, w.top + r->top - px(t, EDGE)}, &side);
    if (next && by_key)
        for (int i = 0; i < next->count; ++i)
            if (usable(&next->rows[i])) { select_row(t, next, i); break; }
}
static void choose(Track *t, Level *l) {
    if (l->selected < 0 || !usable(&l->rows[l->selected])) return;
    const MenuItem *m = &l->rows[l->selected].item;
    if (m->submenu) {
        open_selected(t, l, 1);
        return;
    }
    t->chosen = m->id;
    t->done = 2;
}
static uintptr_t __stdcall popup_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    Track *t = (Track *)GetWindowLongPtrW(h, -21);
    Level *level = NULL;
    for (int i = 0; t && i < t->depth; ++i)
        if (t->levels[i].window == h) level = &t->levels[i];
    if (!level) return DefWindowProcW(h, message, w, l);
    int y = (short)(l >> 16), x = (short)l;
    switch (message) {
    case 0x14: return 1; // WM_ERASEBKGND
    case 0x0f: {         // WM_PAINT
        Paint p;
        uintptr_t dc = BeginPaint(h, &p), old = SelectObject(dc, t->font);
        fill(dc, (Rect){0, 0, level->width, level->height}, quiet());
        fill(dc, (Rect){1, 1, level->width - 1, level->height - 1}, GetSysColor(4));
        SetBkMode(dc, 1);
        for (int i = 0; i < level->count; ++i)
            if (in_view(t, level, i)) draw_row(t, level, dc, i);
        draw_strips(t, level, dc);
        SelectObject(dc, old);
        EndPaint(h, &p);
        return 0;
    }
    case 0x200: { // WM_MOUSEMOVE
        int row = x < 0 || x >= level->width ? -1 : row_at(t, level, y);
        level->scrolling = on_strip(t, level, y);
        if (level->scrolling) SetTimer(h, SCROLL, 40, NULL);
        else KillTimer(h, SCROLL);
        if (row == level->selected) return 0;
        select_row(t, level, row);
        SetTimer(h, OPEN, 250, NULL);
        return 0;
    }
    case 0x202: case 0x205: // button up
        if (x < 0 || x >= level->width) return 0;
        if (on_strip(t, level, y)) return 0;
        select_row(t, level, row_at(t, level, y));
        choose(t, level);
        return 0;
    case 0x20a: // WM_MOUSEWHEEL
        close_from(t, (int)(level - t->levels) + 1);
        if (scroll(level, (short)(w >> 16) > 0 ? -px(t, 3 * LINE) : px(t, 3 * LINE))) {
            KillTimer(h, OPEN);
            select_at(t, level, (Point){x, y}); // the wheel tells the place on the screen
        }
        return 0;
    case 0x113: // WM_TIMER
        if (w == SCROLL) {
            Point at;
            Rect place;
            GetCursorPos(&at);
            GetWindowRect(h, &place);
            int way = !level->scrolling || at.x < place.left || at.x >= place.right || at.y < place.top || at.y >= place.bottom ? 0 : on_strip(t, level, at.y - place.top);
            if (way) scroll(level, way * px(t, 10));
            else KillTimer(h, SCROLL);
            return 0;
        }
        if (w == OPEN) {
            KillTimer(h, OPEN);
            open_selected(t, level, 0);
        } else if (w == WATCH) {
            Hwnd front = GetForegroundWindow();
            int mine = 0;
            for (int i = 0; i < t->depth; ++i) mine |= t->levels[i].window == front;
            // The first look may come before the window is in front.
            if (mine) t->seen = 1;
            else if (t->seen) t->done = 1;
        }
        return 0;
    case 0x10: t->done = 1; return 0; // WM_CLOSE
    }
    return DefWindowProcW(h, message, w, l);
}
static Level *open_level(Track *t, uintptr_t menu, u32 index, Point at, const Rect *beside) {
    if (t->depth == LEVELS || !IsMenu(menu)) return NULL;
    tell(t, 0x117, menu, index); // WM_INITMENUPOPUP, may change the items
    Level *l = &t->levels[t->depth];
    Row *rows = calloc(ITEMS, sizeof *rows);
    if (!rows) return NULL;
    *l = (Level){.menu = menu, .rows = rows, .selected = -1};
    while (l->count < ITEMS && wxe_menu_item(menu, (u32)l->count, &rows[l->count].item)) ++l->count;
    if (!l->count) {
        free(rows);
        tell(t, 0x125, menu, 0);
        return NULL;
    }
    measure(t, l);
    Monitor m = {.size = sizeof m};
    Rect area = {0, 0, 1024, 768};
    if (GetMonitorInfoW(MonitorFromPoint(at, 2), &m)) area = m.work;
    if (l->height > area.bottom - area.top) l->height = area.bottom - area.top;
    int x = at.x, y = at.y;
    if (!beside) {
        x -= t->flags & RIGHT ? l->width : t->flags & CENTER ? l->width / 2 : 0;
        y -= t->flags & BOTTOM ? l->height : t->flags & MIDDLE ? l->height / 2 : 0;
        if (y + l->height > area.bottom && at.y - l->height >= area.top) y = at.y - l->height;
    } else if (x + l->width > area.right) x = beside->left - l->width + 3;
    if (x + l->width > area.right) x = area.right - l->width;
    if (y + l->height > area.bottom) y = area.bottom - l->height;
    if (x < area.left) x = area.left;
    if (y < area.top) y = area.top;
    static u32 registered;
    static const u16 name[] = L"WxePopupMenu";
    if (!__atomic_exchange_n(&registered, 1, __ATOMIC_ACQ_REL)) {
        Class c = {.size = sizeof c, .proc = popup_proc, .cursor = LoadCursorW(0, 32512), .name = name};
        RegisterClassExW(&c);
    }
    // A tool window: no entry in the Dock.
    l->window = CreateWindowExW(0x88, (uintptr_t)name, L"", 0x80000000u, x, y, l->width, l->height, t->owner, 0, 0, NULL);
    if (!l->window) {
        free(rows);
        *l = (Level){0};
        return NULL;
    }
    ++t->depth;
    SetWindowLongPtrW(l->window, -21, (uintptr_t)t);
    ShowWindow(l->window, 5);
    SetForegroundWindow(l->window);
    if (t->depth == 1) SetTimer(l->window, WATCH, 100, NULL);
    return l;
}
static void step(Track *t, Level *l, int by) {
    int i = l->selected < 0 && by < 0 ? 0 : l->selected;
    for (int n = 0; n < l->count; ++n) {
        i = (i + by + l->count) % l->count;
        if (usable(&l->rows[i])) { show_row(t, l, i); select_row(t, l, i); return; }
    }
}
static void key(Track *t, u32 code) {
    Level *l = &t->levels[t->depth - 1];
    l->scrolling = 0; // or the row that a key selects would move out of sight
    switch (code) {
    case 0x26: step(t, l, -1); break;
    case 0x28: step(t, l, 1); break;
    case 0x27: open_selected(t, l, 1); break;
    case 0x0d: choose(t, l); break;
    case 0x12: case 0x79: t->done = 1; break; // Alt, F10
    case 0x1b: case 0x25:
        if (t->depth > 1) {
            close_from(t, t->depth - 1);
            SetForegroundWindow(t->levels[t->depth - 1].window);
        } else if (code == 0x1b) t->done = 1;
    }
}
static u32 folded(u32 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static void letter(Track *t, u32 c) {
    Level *l = &t->levels[t->depth - 1];
    for (int i = 0; i < l->count; ++i) {
        if (!usable(&l->rows[i])) continue;
        for (const u16 *s = l->rows[i].item.text; *s; ++s) {
            if (*s != '&') continue;
            if (*++s == '&') continue;
            if (!*s) break;
            if (folded(*s) != folded(c)) break;
            select_row(t, l, i);
            choose(t, l);
            return;
        }
    }
}
int WIN(EndMenu, 0) EndMenu(void) {
    int found = 0;
    while (__atomic_exchange_n(&tracking_lock, 1, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    if (tracking && tracking->thread == GetCurrentThreadId()) tracking->done = found = 1;
    __atomic_store_n(&tracking_lock, 0, __ATOMIC_RELEASE);
    return found;
}
int WIN(TrackPopupMenuEx, 24) TrackPopupMenuEx(uintptr_t menu, u32 flags, int x, int y, Hwnd owner, const void *params) {
    (void)params; // the area to keep free is only a wish
    if (!IsMenu(menu)) return fail(1401);
    if (!IsWindow(owner)) return fail(1400);
    Track *t = calloc(1, sizeof *t);
    if (!t) return fail(8);
    *t = (Track){.owner = owner, .flags = flags, .thread = GetCurrentThreadId()};
    t->dpi = (int)GetDpiForWindow(owner);
    if (t->dpi < 96) t->dpi = 96;
    while (__atomic_exchange_n(&tracking_lock, 1, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    int busy = tracking != NULL;
    if (!busy) tracking = t;
    __atomic_store_n(&tracking_lock, 0, __ATOMIC_RELEASE);
    if (busy) {
        free(t);
        return fail(1446); // ERROR_POPUP_ALREADY_ACTIVE
    }
    t->font = CreateFontW(-px(t, 13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    Hwnd front = GetForegroundWindow();
    tell(t, 0x211, 1, 0);    // WM_ENTERMENULOOP
    tell(t, 0x116, menu, 0); // WM_INITMENU
    int shown = open_level(t, menu, 0, (Point){x, y}, NULL) != NULL;
    Message m;
    while (shown && !t->done) {
        int got = GetMessageW(&m, 0, 0, 0);
        if (got <= 0) {
            if (!got) PostQuitMessage((int)m.w); // the outer loop ends as well
            break;
        }
        if (!IsWindow(owner)) break;
        if (m.message == 0x100 || m.message == 0x104) {
            TranslateMessage(&m);
            key(t, (u32)m.w);
        } else if (m.message == 0x102 || m.message == 0x106) letter(t, (u32)m.w);
        else if (m.message != 0x101 && m.message != 0x105) DispatchMessageW(&m);
    }
    int picked = t->done == 2;
    u32 command = t->chosen;
    int depth = t->depth;
    close_from(t, 0);
    if (shown) tell(t, 0x11f, 0xffff0000u, 0);
    tell(t, 0x212, 1, 0); // WM_EXITMENULOOP
    if (depth && picked && IsWindow(front)) SetForegroundWindow(front);
    DeleteObject(t->font);
    while (__atomic_exchange_n(&tracking_lock, 1, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    tracking = NULL;
    __atomic_store_n(&tracking_lock, 0, __ATOMIC_RELEASE);
    free(t);
    if (flags & RETURN) return picked ? (int)command : 0;
    if (picked) PostMessageW(owner, 0x111, command & 0xffff, 0); // WM_COMMAND
    return shown;
}
int WIN(TrackPopupMenu, 28) TrackPopupMenu(uintptr_t menu, u32 flags, int x, int y, int reserved, Hwnd owner, const void *area) {
    (void)area;
    return reserved ? fail(87) : TrackPopupMenuEx(menu, flags, x, y, owner, NULL);
}
