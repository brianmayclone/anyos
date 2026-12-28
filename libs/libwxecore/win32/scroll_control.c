// SPDX-License-Identifier: MIT
// ScrollBar: a scroll bar that is a window of its own. It never moves its thumb
// itself. It tells its parent with WM_HSCROLL or WM_VSCROLL what the user wants,
// and the program answers with a new position.
#include "control_kit.h"
#include "scroll_control.h"
typedef struct { u32 size, mask; int min, max; u32 page; int pos, track; } ScrollInfo;
int __stdcall GetScrollInfo(uintptr_t, u32, ScrollInfo *);
int __stdcall SetScrollInfo(uintptr_t, u32, const ScrollInfo *, int);
int __stdcall GetScrollBarInfo(uintptr_t, int, void *);
int __stdcall GetSystemMetrics(int);
uintptr_t __stdcall GetParent(uintptr_t);
int __stdcall IsWindow(uintptr_t);
int __stdcall IsWindowEnabled(uintptr_t);
uintptr_t __stdcall SetTimer(uintptr_t, uintptr_t, u32, uintptr_t);
int __stdcall KillTimer(uintptr_t, uintptr_t);

enum { SBS_VERT = 1, SBS_BOX = 8 | 16, SB_CTL = 2, SIF_ALL = 7, SIF_POS = 4, SIF_RANGE = 1, REPEAT = 1 };
enum { LINE_BACK, LINE_ON, PAGE_BACK, PAGE_ON, THUMB_DONE, THUMB_MOVES, TO_START, TO_END, FINISHED, NOTHING = -1 };
enum { FIRST_PAUSE = 400, NEXT_PAUSE = 50, LEAST_THUMB = 16, THUMB_GAP = 3 };
typedef struct {
    uintptr_t font;
    int pressed;    // what the button is held down on, or NOTHING
    int grip, drag; // distance of the pointer from the start of the thumb, last position told
    int off;        // arrows that SBM_ENABLE_ARROWS has switched off
} Scroll;
typedef struct { int length, button, thumb, size, travel, first, position; } Layout;

static int is_vertical(uintptr_t h) { return (style_of(h) & SBS_VERT) != 0; }
static int along(uintptr_t h, uintptr_t point) {
    return is_vertical(h) ? (int16_t)(point >> 16) : (int16_t)point;
}
static Layout layout(uintptr_t h, const Scroll *s) {
    int client[4] = {0};
    ScrollInfo info = {.size = sizeof info, .mask = SIF_ALL};
    GetClientRect(h, client);
    GetScrollInfo(h, SB_CTL, &info);
    Layout a = {.length = is_vertical(h) ? client[3] : client[2], .first = info.min, .position = info.pos};
    a.button = GetSystemMetrics(is_vertical(h) ? 20 : 21);
    if (a.button > a.length / 2) a.button = a.length / 2;
    const int track = a.length - 2 * a.button;
    const double count = (double)info.max - info.min + 1, travel = count - (info.page ? info.page : 1);
    if (travel <= 0 || track <= LEAST_THUMB || s->off == 3 || !IsWindowEnabled(h)) return a;
    a.travel = travel > INT32_MAX ? INT32_MAX : (int)travel;
    a.size = info.page ? (int)(track * (double)info.page / count) : a.button;
    if (a.size < LEAST_THUMB) a.size = LEAST_THUMB;
    const int position = s->pressed == THUMB_MOVES ? s->drag : info.pos;
    a.thumb = a.button + (int)((track - a.size) * ((double)position - info.min) / a.travel);
    return a;
}
static int hit(const Layout *a, int at) {
    if (at < 0 || at >= a->length || !a->size) return NOTHING;
    if (at < a->button) return LINE_BACK;
    if (at >= a->length - a->button) return LINE_ON;
    return at < a->thumb ? PAGE_BACK : at >= a->thumb + a->size ? PAGE_ON : THUMB_MOVES;
}
// The parent can end the control while it hears this.
static int say(uintptr_t h, int code, int position) {
    const uintptr_t parent = GetParent(h);
    if (parent) SendMessageW(parent, is_vertical(h) ? 0x115 : 0x114, (u16)code | (uintptr_t)(u16)position << 16, h);
    return IsWindow(h);
}

// An arrow of lines that become longer, pointing to the start or the end.
static void arrow(uintptr_t dc, int vertical, int x, int y, int w, int h, int on, u32 color) {
    const int rows = 4, middle = vertical ? x + w / 2 : y + h / 2;
    const int from = vertical ? y + (h - rows) / 2 : x + (w - rows) / 2;
    for (int i = 0; i < rows; ++i) {
        const int half = on ? rows - 1 - i : i;
        if (vertical) box(dc, middle - half, from + i, 2 * half + 1, 1, color);
        else box(dc, from + i, middle - half, 1, 2 * half + 1, color);
    }
}
static void paint(uintptr_t h, const Scroll *s, uintptr_t target) {
    Sheet sheet;
    if (!open_sheet(&sheet, h, target, 0)) return;
    const int vertical = is_vertical(h), w = sheet.width, tall = sheet.height;
    box(sheet.dc, 0, 0, w, tall, GetSysColor(COLOR_FACE));
    if (!(style_of(h) & SBS_BOX)) {
        const Layout a = layout(h, s);
        const u32 ink = GetSysColor(a.size ? COLOR_TEXT : COLOR_LINE), line = GetSysColor(COLOR_LINE);
        const int b = a.button;
        arrow(sheet.dc, vertical, 0, 0, vertical ? w : b, vertical ? b : tall, 0, s->off & 1 ? line : ink);
        arrow(sheet.dc, vertical, vertical ? 0 : w - b, vertical ? tall - b : 0, vertical ? w : b, vertical ? b : tall, 1,
              s->off & 2 ? line : ink);
        if (a.size && vertical) box(sheet.dc, THUMB_GAP, a.thumb, w - 2 * THUMB_GAP, a.size, line);
        else if (a.size) box(sheet.dc, a.thumb, THUMB_GAP, a.size, tall - 2 * THUMB_GAP, line);
    }
    close_sheet(&sheet);
}

static void press(uintptr_t h, Scroll *s, uintptr_t point) {
    if (style_of(h) & SBS_BOX) return;
    const Layout a = layout(h, s);
    const int at = along(h, point), code = hit(&a, at);
    if (code == NOTHING || (code == LINE_BACK && s->off & 1) || (code == LINE_ON && s->off & 2)) return;
    SetCapture(h);
    s->pressed = code;
    if (code == THUMB_MOVES) {
        s->grip = at - a.thumb, s->drag = a.position;
        wxe_scroll_track(h, SB_CTL, 1, s->drag);
        say(h, THUMB_MOVES, s->drag);
    } else {
        SetTimer(h, REPEAT, FIRST_PAUSE, 0);
        say(h, code, 0);
    }
}
static void drag(uintptr_t h, Scroll *s, uintptr_t point) {
    const Layout a = layout(h, s);
    const int room = a.length - 2 * a.button - a.size;
    if (!a.size || room <= 0) return;
    int at = along(h, point) - s->grip - a.button;
    if (at < 0) at = 0;
    if (at > room) at = room;
    const int position = (int)(a.first + (double)at * a.travel / room + .5);
    if (position == s->drag) return;
    s->drag = position;
    wxe_scroll_track(h, SB_CTL, 1, position);
    InvalidateRect(h, NULL, 0);
    say(h, THUMB_MOVES, position);
}
// The end of a press, by the button or because another window took the pointer.
static void let_go(uintptr_t h, Scroll *s) {
    const int code = s->pressed, position = s->drag;
    if (code == NOTHING) return;
    s->pressed = NOTHING;
    KillTimer(h, REPEAT);
    if (GetCapture() == h) ReleaseCapture();
    InvalidateRect(h, NULL, 0);
    if (code == THUMB_MOVES && !say(h, THUMB_DONE, position)) return;
    wxe_scroll_track(h, SB_CTL, 0, 0);
    say(h, FINISHED, 0);
}
static int key_code(uintptr_t key, int vertical) {
    switch (key) {
    case 0x21: return PAGE_BACK;
    case 0x22: return PAGE_ON;
    case 0x23: return TO_END;
    case 0x24: return TO_START;
    case 0x25: return vertical ? NOTHING : LINE_BACK;
    case 0x26: return vertical ? LINE_BACK : NOTHING;
    case 0x27: return vertical ? NOTHING : LINE_ON;
    case 0x28: return vertical ? LINE_ON : NOTHING;
    }
    return NOTHING;
}

uintptr_t __stdcall wxe_scroll_control_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Scroll *s = (Scroll *)GetWindowLongPtrW(h, 0);
    ScrollInfo info = {.size = sizeof info, .mask = SIF_ALL};
    if (m == 1) { // WM_CREATE
        if (!(s = allocate(sizeof *s))) return UINTPTR_MAX;
        s->pressed = NOTHING;
        SetWindowLongPtrW(h, 0, (uintptr_t)s);
        return 0;
    }
    if (!s) return DefWindowProcW(h, m, w, l);
    switch (m) {
    case 0x82: // WM_NCDESTROY
        KillTimer(h, REPEAT);
        SetWindowLongPtrW(h, 0, 0);
        release(s);
        return 0;
    case 0x0f: {
        uint8_t ps[80];
        const uintptr_t dc = w ? w : BeginPaint(h, ps);
        if (dc) paint(h, s, dc);
        if (!w) EndPaint(h, ps);
        return 0;
    }
    case 0x318: paint(h, s, w); return 0; // WM_PRINTCLIENT
    case 0x14: return 1;
    case 0x05: case 0x0a: InvalidateRect(h, NULL, 0); return 0; // WM_SIZE, WM_ENABLE
    case 0x30: s->font = w; return 0;
    case 0x31: return s->font;
    case 0x87: return 1; // WM_GETDLGCODE: DLGC_WANTARROWS
    case 0x201: case 0x203:
        if (style_of(h) & 0x10000) SetFocus(h); // WS_TABSTOP
        press(h, s, l);
        return 0;
    case 0x200:
        if (s->pressed == THUMB_MOVES) drag(h, s, l);
        return 0;
    case 0x202: case 0x215: let_go(h, s); return 0; // WM_LBUTTONUP, WM_CAPTURECHANGED
    case 0x113:
        if (w != REPEAT) break;
        if (s->pressed == NOTHING || s->pressed == THUMB_MOVES) { KillTimer(h, REPEAT); return 0; }
        SetTimer(h, REPEAT, NEXT_PAUSE, 0);
        say(h, s->pressed, 0);
        return 0;
    case 0x100: {
        const int code = key_code(w, is_vertical(h));
        if (code == NOTHING) break;
        if (say(h, code, 0)) say(h, FINISHED, 0);
        return 0;
    }
    case 0xe0: { // SBM_SETPOS
        GetScrollInfo(h, SB_CTL, &info);
        const int before = info.pos;
        info.mask = SIF_POS, info.pos = (int)w;
        SetScrollInfo(h, SB_CTL, &info, l != 0);
        return (uintptr_t)(intptr_t)before;
    }
    case 0xe1: return GetScrollInfo(h, SB_CTL, &info) ? (uintptr_t)(intptr_t)info.pos : 0;
    case 0xe2: case 0xe6: { // SBM_SETRANGE, SBM_SETRANGEREDRAW: the former position if it changed
        GetScrollInfo(h, SB_CTL, &info);
        const int before = info.pos;
        info.mask = SIF_RANGE, info.min = (int)w, info.max = (int)l;
        return SetScrollInfo(h, SB_CTL, &info, m == 0xe6) != before ? (uintptr_t)(intptr_t)before : 0;
    }
    case 0xe3: // SBM_GETRANGE
        GetScrollInfo(h, SB_CTL, &info);
        if (w) *(int *)w = info.min;
        if (l) *(int *)l = info.max;
        return 0;
    case 0xe4: { // SBM_ENABLE_ARROWS
        const int changed = s->off != (int)(w & 3);
        s->off = (int)(w & 3);
        if (changed) InvalidateRect(h, NULL, 0);
        return (uintptr_t)changed;
    }
    case 0xe9: return (uintptr_t)(intptr_t)SetScrollInfo(h, SB_CTL, (const ScrollInfo *)l, w != 0);
    case 0xea: return (uintptr_t)GetScrollInfo(h, SB_CTL, (ScrollInfo *)l);
    case 0xeb: return (uintptr_t)GetScrollBarInfo(h, -4, (void *)l);
    }
    return DefWindowProcW(h, m, w, l);
}
