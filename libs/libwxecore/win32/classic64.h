// SPDX-License-Identifier: MIT
// Legacy common controls. Register real child classes in the process. All labels and AVI frames stay here.
#pragma once
#include "header_control.h"
#include "list_view.h"
#include "combo_ex.h"
#include "rebar.h"
#include "scroll_control.h"
#include "status_bar.h"
#include "static_box.h"
#include "tool_bar.h"
#include "tree_view.h"
#ifdef _M_X64
#include "resource.h"
uintptr_t WIN(SetTimer, 16) SetTimer(uintptr_t, uintptr_t, u32, uintptr_t);
int WIN(KillTimer, 8) KillTimer(uintptr_t, uintptr_t);
#endif

enum LegacyClass { TRACK_CTL, SPIN_CTL, HOTKEY_CTL, ANIMATE_CTL };
typedef struct {
    int width, height, pitch, bytes, bottom_up;
    u32 delay, count, current, first, last, repeat;
    uintptr_t timer;
    const unsigned char *frames[256];
} LegacyClip;
typedef struct {
    int low, high, position;
    uintptr_t buddy;
    LegacyClip *clip;
} LegacyControl;
#ifdef _M_X64
#include "classic_avi64.h"
#endif

// The part of a length that a position between two ends covers. The PE32
// build has no 64-bit integer division.
static int legacy_scale(int position, int low, int high, double length) {
    return (int)(((double)position - low) * length / ((double)high - low));
}
static void legacy_box(uintptr_t dc, int x, int y, int w, int h, u32 color) {
    int rect[] = {x, y, x + w, y + h};
    SetBkColor(dc, color);
    ExtTextOutW(dc, 0, 0, 2, rect, NULL, 0, NULL);
}
#ifdef _M_IX86
static void legacy_draw(uintptr_t h, uintptr_t target, LegacyControl *c, enum LegacyClass kind) {
#else
static void legacy_paint(uintptr_t h, LegacyControl *c, enum LegacyClass kind) {
#endif
    int rect[4];
    if (!GetClientRect(h, rect)) return;
    int width = rect[2], height = rect[3];
    if (width <= 0 || height <= 0 || width > 4096 || height > 4096 ||
        width * height > 1048576) return;
    uintptr_t dc = CreateCompatibleDC(0);
    if (!dc) return;
    uintptr_t bitmap = CreateCompatibleBitmap(dc, width, height);
    uintptr_t old = bitmap ? SelectObject(dc, bitmap) : 0;
    if (old) {
        SetBkMode(dc, 1);
        SetTextColor(dc, GetSysColor(8));
        legacy_box(dc, 0, 0, width, height, GetSysColor(15));
        if (kind == TRACK_CTL) {
            int x = c->high == c->low ? 0 :
                legacy_scale(c->position, c->low, c->high, width - 8);
            legacy_box(dc, 0, height/2, width, 2, GetSysColor(16));
            legacy_box(dc, x, 1, 8, height - 2, GetSysColor(13));
        } else if (kind == SPIN_CTL) {
            int top[] = {0, 0, width, height/2}, bottom[] = {0, height/2, width, height};
            DrawTextW(dc, L"+", 1, top, 0x25);
            DrawTextW(dc, L"-", 1, bottom, 0x25);
        } else if (kind == HOTKEY_CTL) {
            u16 text[32];
            int n = 0;
            const u16 *labels[] = {L"Shift+", L"Ctrl+", L"Alt+"};
            for (int i = 0; i < 3; i++)
                if (c->position & (256 << i))
                    for (int j = 0; labels[i][j]; j++) text[n++] = labels[i][j];
            if (c->position & 255) text[n++] = c->position & 255;
            DrawTextW(dc, text, n, rect, 0x824);
        }
#ifdef _M_IX86
        BitBlt(target, 0, 0, width, height, dc, 0, 0, 0xcc0020);
#else
        int w, v, pitch;
        u32 *pixels = wxe_dc_pixels(dc, &w, &v, &pitch);
        if (pixels && w == width && v == height && pitch == w) {
            if (c->clip) legacy_clip_draw(c->clip, pixels, w, v);
            WxeControlPixels(h, w, v, pixels);
        }
#endif
        SelectObject(dc, old);
    }
    DeleteDC(dc);
    if (bitmap) DeleteObject(bitmap);
}
#ifdef _M_IX86
static void legacy_paint(uintptr_t h, LegacyControl *c, enum LegacyClass kind) {
    u32 paint[16];
    uintptr_t dc = BeginPaint(h, paint);
    if (!dc) return;
    legacy_draw(h, dc, c, kind);
    EndPaint(h, paint);
}
#endif

static uintptr_t legacy_change(LegacyControl *c, enum LegacyClass k, u32 m, uintptr_t w, uintptr_t l) {
    if (k == HOTKEY_CTL) {
        if (m == 0x402) return c->position;
        if (m == 0x401) c->position = w & 0xffff;
        if (m == 0x100 && w >= 32 && w < 127) c->position = w;
        return 0;
    }
    int previous = c->position;
    int64_t next = previous;
    if (k == TRACK_CTL) {
        switch (m) {
        case 0x400: return c->position;
        case 0x401: return c->low;
        case 0x402: return c->high;
        case 0x405: next = (int)l; break;
        case 0x406: c->low = (int16_t)l; c->high = (int16_t)(l >> 16); break;
        case 0x407: c->low = l; break;
        case 0x408: c->high = l; break;
        }
    } else {
        switch (m) {
        case 0x465: c->low = (int16_t)(l >> 16); c->high = (int16_t)l; break;
        case 0x466: return ((u32)c->low << 16) | (u16)c->high;
        case 0x467: next = (int16_t)l; break;
        case 0x468: return (u16)c->position;
        case 0x469: { uintptr_t old = c->buddy; c->buddy = w; return old; }
        case 0x46a: return c->buddy;
        case 0x46f: c->low = w; c->high = l; break;
        case 0x470:
            if (w) *(int *)w = c->low;
            if (l) *(int *)l = c->high;
            return 0;
        case 0x471: next = (int)l; break;
        case 0x472: if (l) *(int *)l = 0; return c->position;
        }
    }
    if (m == 0x100) {
        if (w == 37 || w == 40) --next;
        if (w == 38 || w == 39) ++next;
    }
    int lo = c->low, hi = c->high;
    if (lo > hi) { lo = c->high; hi = c->low; }
    c->position = next < lo ? lo : next > hi ? hi : (int)next;
    return k == SPIN_CTL && (m == 0x467 || m == 0x471) ? previous : 0;
}

static uintptr_t legacy_proc(enum LegacyClass kind, uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    LegacyControl *c = (LegacyControl *)GetWindowLongPtrW(h, 0);
    if (m == 1) {
        c = malloc(sizeof *c);
        if (!c) return UINTPTR_MAX;
        *c = (LegacyControl){.high = 100};
        SetWindowLongPtrW(h, 0, (uintptr_t)c);
        return 0;
    }
    if (!c) return DefWindowProcW(h, m, w, l);
    if (m == 0x82) {
        SetWindowLongPtrW(h, 0, 0);
#ifdef _M_X64
        if (c->clip) legacy_clip_close(h, c);
#endif
        free(c);
        return 0;
    }
    if (m == 15) { legacy_paint(h, c, kind); return 0; }
#ifdef _M_X64
    if (kind == ANIMATE_CTL && (m == 0x113 || (m >= 0x464 && m <= 0x468)))
        return legacy_animate(h, c, m, w, l);
#endif
    if (m == 0x201) {
        int r[4], x = (int16_t)l, y = (int16_t)(l >> 16);
        if (!GetClientRect(h, r) || r[2] <= 0 || x < 0 || y < 0 || x >= r[2] || y >= r[3]) return 0;
        if (kind == TRACK_CTL) {
            c->position = c->low + legacy_scale(x, 0, r[2] > 1 ? r[2]-1 : 1, (double)c->high - c->low);
        } else if (kind == SPIN_CTL) {
            legacy_change(c, kind, 0x100, y < r[3]/2 ? 38 : 40, 0);
        }
        InvalidateRect(h, NULL, 0);
        return 0;
    }
    if (kind != ANIMATE_CTL && (m >= 0x400 || m == 0x100)) {
        uintptr_t result = legacy_change(c, kind, m, w, l);
        InvalidateRect(h, NULL, 0);
        return result;
    }
    return DefWindowProcW(h, m, w, l);
}
#ifdef _M_IX86
#define LEGACY_CALL __stdcall
#else
#define LEGACY_CALL
#endif
#define LEGACY_PROC(kind) \
    static uintptr_t LEGACY_CALL proc_##kind(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { \
        return legacy_proc(kind, h, m, w, l); \
    }
LEGACY_PROC(TRACK_CTL)
LEGACY_PROC(SPIN_CTL)
LEGACY_PROC(HOTKEY_CTL)
#ifdef _M_X64
LEGACY_PROC(ANIMATE_CTL)
#endif
#undef LEGACY_PROC

enum { LIST_GROUP = 1 << 16, BARS = 1 << 17, STATIC_GROUP = 1 << 18, SCROLL_GROUP = 1 << 19 }; // apart from the documented ICC_ bits
#ifdef _M_X64
int BitBlt(uintptr_t, int, int, int, int, uintptr_t, int, int, u32);
int FrameRect(uintptr_t, const int *, uintptr_t);
#endif
#include "list_box.h"
static int legacy_register(u32 groups);
#ifdef _M_X64
uintptr_t wxe_list_proc_w(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return list_proc_w(h, m, w, l); }
uintptr_t wxe_list_proc_a(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { return list_proc_a(h, m, w, l); }
uintptr_t wxe_list_procedure(int wide) { return wide ? (uintptr_t)list_proc_w : (uintptr_t)list_proc_a; }
int wxe_list_has_texts(u32 style) { return list_strings(style); }
#endif
static int legacy_register(u32 groups) {
    static const struct {
        u32 group;
        const u16 *name;
        uintptr_t(LEGACY_CALL *proc)(uintptr_t, u32, uintptr_t, uintptr_t);
    } classes[] = {
        {1, L"SysHeader32", wxe_header_proc},
        {1, L"SysListView32", wxe_list_view_proc},
        {2, L"SysTreeView32", wxe_tree_proc},
        {4, L"msctls_trackbar32", proc_TRACK_CTL},
        {4 | BARS, L"ToolbarWindow32", wxe_tool_bar_proc},
        {4 | BARS, L"msctls_statusbar32", wxe_status_bar_proc},
        {0x200, L"ComboBoxEx32", wxe_combo_ex_proc},
        {0x400, L"ReBarWindow32", wxe_rebar_proc},
        {16, L"msctls_updown32", proc_SPIN_CTL},
        {64, L"msctls_hotkey32", proc_HOTKEY_CTL},
        {LIST_GROUP, L"ListBox", list_proc_w},
        {STATIC_GROUP, L"WxeStatic", wxe_static_proc},
        {SCROLL_GROUP, L"ScrollBar", wxe_scroll_control_proc},
#ifdef _M_X64
        {128, L"SysAnimate32", proc_ANIMATE_CTL},
#endif
    };
    enum { DOUBLE_GROUPS = 1 | 2 | 0x400 | LIST_GROUP | BARS | STATIC_GROUP | SCROLL_GROUP,  DOUBLE_CLICKS = 8 };
    static u32 guard, registered;
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
    int ok = 1;
    u32 done = 0;
    for (unsigned i = 0; i < sizeof classes / sizeof classes[0]; i++) {
        if (!(classes[i].group & groups & ~registered)) continue;
#ifdef _M_IX86
        u32 wc[12] = {48, 0x4000 | (classes[i].group & DOUBLE_GROUPS ? DOUBLE_CLICKS : 0), (u32)classes[i].proc, 0, 8, 0, 0, 0, 16, 0, (u32)classes[i].name, 0};
#else
        u32 style = 0x4000 | (classes[i].group & DOUBLE_GROUPS ? DOUBLE_CLICKS : 0);
        uintptr_t wc[10] = {80 | ((uintptr_t)style << 32), (uintptr_t)classes[i].proc, 8ull << 32, 0, 0, 0, 16, 0,
                            (uintptr_t)classes[i].name, 0};
#endif
        if (!RegisterClassExW(wc)) { ok = 0; break; }
        done |= classes[i].group & ~(u32)BARS;
    }
    if (ok) registered |= done;
    __atomic_store_n(&guard, 0, __ATOMIC_RELEASE);
    return ok;
}

// Programs may use these classes before they ask for them, so a class is
// registered as soon as its name appears.
static void register_named(uintptr_t name, int wide) {
    static const struct { const char *name; u32 group; } known[] = {
        {"sysheader32", 1}, {"syslistview32", 1}, {"systreeview32", 2}, {"msctls_trackbar32", 4}, {"msctls_updown32", 16},
        {"toolbarwindow32", 4}, {"msctls_statusbar32", 4}, {"comboboxex32", 0x200}, {"rebarwindow32", 0x400},
        {"msctls_hotkey32", 64}, {"listbox", LIST_GROUP}, {"wxestatic", STATIC_GROUP}, {"scrollbar", SCROLL_GROUP}};
    for (unsigned i = 0; name > 65535 && i < sizeof known / sizeof *known; ++i)
        for (unsigned j = 0;; ++j) {
            u32 c = wide ? ((const u16 *)name)[j] : ((const uint8_t *)name)[j];
            if (c >= 'A' && c <= 'Z') c += 32;
            if (c != (uint8_t)known[i].name[j]) break;
            if (!c) {
                legacy_register(known[i].group);
                return;
            }
        }
}
#ifdef _M_X64
void wxe_classic_class(const u16 *name) { register_named((uintptr_t)name, 1); }
#endif

#ifdef _M_X64
void WIN(InitCommonControls, 0) InitCommonControls(void) { legacy_register(255); }
int WIN(InitCommonControlsEx, 4) InitCommonControlsEx(const u32 *request) {
    if (!request || request[0] != 8) return fail(87);
    if (request[1] & ~(255u | 512u | 1024u | 16384u)) return fail(50);
    return legacy_register(request[1]);
}
#endif
