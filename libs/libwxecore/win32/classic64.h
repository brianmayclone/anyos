// SPDX-License-Identifier: MIT
// Legacy common controls. Register real child classes in the process. All item handles, labels and AVI frames stay here.
#pragma once
#ifdef _M_X64
#include "resource.h"
uintptr_t WIN(SetTimer, 16) SetTimer(uintptr_t, uintptr_t, u32, uintptr_t);
int WIN(KillTimer, 8) KillTimer(uintptr_t, uintptr_t);
#endif

enum LegacyClass { HEADER_CTL, TREE_CTL, TRACK_CTL, SPIN_CTL, HOTKEY_CTL, ANIMATE_CTL };
typedef struct {
    uintptr_t id, parent, data;
    int width, expanded;
    u16 label[128];
} LegacyItem;
typedef struct {
    int width, height, pitch, bytes, bottom_up;
    u32 delay, count, current, first, last, repeat;
    uintptr_t timer;
    const unsigned char *frames[256];
} LegacyClip;
typedef struct {
    int low, high, position, count, notify_format;
    uintptr_t selected, sequence, buddy;
    LegacyItem *items;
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
static int legacy_find(LegacyControl *c, uintptr_t id) {
    for (int i = 0; i < c->count; i++)
        if (c->items[i].id == id) return i;
    return -1;
}
static int legacy_depth(LegacyControl *c, int index) {
    int depth = 0;
    while ((index = legacy_find(c, c->items[index].parent)) >= 0) {
        if (!c->items[index].expanded) return -1;
        depth++;
    }
    return depth;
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
        legacy_box(dc, 0, 0, width, height, GetSysColor(kind == TREE_CTL ? 5 : 15));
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
        } else if (kind == TREE_CTL || kind == HEADER_CTL) {
            int x = 0, y = 0;
            for (int i = 0; i < c->count; ++i) {
                LegacyItem *item = c->items + i;
                if (kind == TREE_CTL) {
                    int depth = legacy_depth(c, i);
                    if (depth < 0) continue;
                    x = depth * 14;
                    if (item->id == c->selected)
                        legacy_box(dc, 0, y, width, 18, 0xf9dcbe);
                }
                int right = kind == TREE_CTL ? width : x + item->width;
                int bottom = kind == TREE_CTL ? y + 18 : height;
                int bounds[] = {x + 3, y, right, bottom};
                DrawTextW(dc, item->label, -1, bounds, 0x824);
                if (kind == TREE_CTL) y = bottom;
                else {
                    legacy_box(dc, right - 1, 0, 1, height, GetSysColor(16));
                    x = right;
                }
            }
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

static void legacy_label(LegacyItem *item, const u16 *s) {
    if (!s || (uintptr_t)s == UINTPTR_MAX) return;
    int i = 0;
    while (i < 127 && s[i]) { item->label[i] = s[i]; i++; }
    item->label[i] = 0;
}
static int legacy_insert(LegacyControl *c, int index, LegacyItem *item) {
    if (index < 0 || index > c->count || c->count == 256) return 0;
    if (!c->items) c->items = malloc(256 * sizeof *item);
    if (!c->items) return 0;
    for (int i = c->count; i > index; --i) c->items[i] = c->items[i-1];
    c->items[index] = *item;
    c->count++;
    return 1;
}
static void legacy_remove(LegacyControl *c, int index) {
    if (c->selected == c->items[index].id) c->selected = 0;
    for (int i = index; i+1 < c->count; ++i) c->items[i] = c->items[i+1];
    --c->count;
}

typedef struct {
    u32 mask;
    uintptr_t item;
    u32 state, state_mask;
    u16 *text;
    int capacity, image, selected_image, children;
    uintptr_t data;
} LegacyTreeItem;

#ifdef _M_X64
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif

// NMTREEVIEW uses native-width item and data fields. Copy both items
// before calling the parent, which may delete the tree while handling it.
static void legacy_selected(uintptr_t h, LegacyControl *c, uintptr_t previous, u32 action) {
    if (previous == c->selected) return;
    struct {
        uintptr_t hwnd, id;
        u32 code;
#ifdef _M_X64
        u32 padding;
#endif
        u32 action;
        LegacyTreeItem old, current;
        int x, y;
    } n = {.hwnd = h, .id = GetWindowLongPtrW(h, -12),
           .code = c->notify_format == 1 ? -402u : -451u, .action = action};
    int i = legacy_find(c, previous), j = legacy_find(c, c->selected);
    if (i >= 0) n.old = (LegacyTreeItem){.mask = 28, .item = previous, .data = c->items[i].data};
    if (j >= 0) n.current = (LegacyTreeItem){.mask = 28, .item = c->selected,
                                            .state = 2, .data = c->items[j].data};
    SendMessageW(GetWindowLongPtrW(h, -8), 0x4e, n.id, (uintptr_t)&n);
}

static uintptr_t legacy_tree(LegacyControl *c, u32 m, uintptr_t w, uintptr_t l) {
    switch (m) {
    case 0x2005: { // CCM_SETUNICODEFORMAT
        int old = c->notify_format != 1;
        c->notify_format = w ? 2 : 1;
        return old;
    }
    case 0x2006: return c->notify_format != 1;
    case 0x1100: // TVM_INSERTITEMA
    case 0x1132: { // TVM_INSERTITEMW
        if (!l) return 0;
        uintptr_t parent = *(uintptr_t *)l;
        if (parent == (uintptr_t)-65536) parent = 0;
        if (parent && legacy_find(c, parent) < 0) return 0;
        LegacyTreeItem *src = (LegacyTreeItem *)(l + 2 * sizeof(uintptr_t));
        LegacyItem item = {.id = ++c->sequence, .parent = parent};
        if (!c->notify_format) c->notify_format = m == 0x1100 ? 1 : 2;
        if (src->mask & 1) {
            if (m == 0x1132) legacy_label(&item, src->text);
            else if (src->text && (uintptr_t)src->text != UINTPTR_MAX) {
                const char *label = (const char *)src->text;
                int len = 0;
                while (len < 127 && label[len]) ++len;
                if (len) MultiByteToWideChar(0, 0, label, len, item.label, 127);
            }
        }
        if (src->mask & 4) item.data = src->data;
        if (src->mask & 8) item.expanded = !!(src->state & 32);
        int index = parent ? legacy_find(c, parent) + 1 : 0;
        uintptr_t after = ((uintptr_t *)l)[1];
        if (after != (uintptr_t)-65535) { // TVI_FIRST
            if (after && after != (uintptr_t)-65534) {
                int prev = legacy_find(c, after);
                if (prev < 0 || c->items[prev].parent != parent) return 0;
                parent = after;
                index = prev + 1;
            }
            int root = index;
            while (index < c->count && (c->items[index].parent == parent ||
                   legacy_find(c, c->items[index].parent) >= root)) ++index;
        }
        return legacy_insert(c, index, &item) ? item.id : 0;
    }
    case 0x1101: { // TVM_DELETEITEM
        if (!l || l == (uintptr_t)-65536) {
            c->count = 0;
            c->selected = 0;
            return 1;
        }
        int i = legacy_find(c, l);
        if (i < 0) return 0;
        int end = i + 1;
        while (end < c->count && legacy_find(c, c->items[end].parent) >= i) end++;
        while (end > i) legacy_remove(c, --end);
        return 1;
    }
    case 0x1102: {
        int i = legacy_find(c, l);
        if (i < 0) return 0;
        c->items[i].expanded = (w & 3) == 3 ? !c->items[i].expanded : (w & 3) == 2;
        return 1;
    }
    case 0x1105: return c->count;
    case 0x110a: { // TVM_GETNEXTITEM
        if (!w) return c->count ? c->items[0].id : 0;
        if (w == 9) return c->selected;
        int i = legacy_find(c, l);
        if (i < 0) return 0;
        if (w == 3) return c->items[i].parent;
        if (w != 1 && w != 2 && w != 4) return 0;
        int step = w == 2 ? -1 : 1;
        uintptr_t parent = w == 4 ? l : c->items[i].parent;
        for (i += step; i >= 0 && i < c->count; i += step)
            if (c->items[i].parent == parent) return c->items[i].id;
        return 0;
    }
    case 0x110b:
        if (w != 9 || (l && legacy_find(c, l) < 0)) return 0;
        c->selected = l;
        return 1;
    case 0x110c: // TVM_GETITEMA
    case 0x113e: { // TVM_GETITEMW
        LegacyTreeItem *dst = (LegacyTreeItem *)l;
        int i = dst ? legacy_find(c, dst->item) : -1;
        if (i < 0) return 0;
        LegacyItem *item = c->items + i;
        if (dst->mask & 4) dst->data = item->data;
        if ((dst->mask & 1) && dst->text && dst->capacity > 0) {
            if (m == 0x110c) {
                char text[512];
                int n = WideCharToMultiByte(0, 0, item->label, -1, text, sizeof text, NULL, NULL);
                if (n <= 0) return 0;
                int len = (n < dst->capacity ? n : dst->capacity) - 1;
                __builtin_memcpy(dst->text, text, len);
                ((char *)dst->text)[len] = 0;
                return 1;
            }
            int j = 0;
            while (j+1 < dst->capacity && item->label[j]) { dst->text[j] = item->label[j]; j++; }
            dst->text[j] = 0;
        }
        return 1;
    }
    }
    return 0;
}
static uintptr_t legacy_change(LegacyControl *c, enum LegacyClass k, u32 m, uintptr_t w, uintptr_t l) {
    if (k == TREE_CTL) return legacy_tree(c, m, w, l);
    if (k == HEADER_CTL) {
        if (m == 0x1200) return c->count;
        if (m == 0x120a && l) { // HDM_INSERTITEMW
            LegacyItem item = {.width = 64};
            if (*(u32 *)l & 1) item.width = ((int *)l)[1];
            if (*(u32 *)l & 2) legacy_label(&item, *(const u16 **)(l + 8));
            if (item.width < 0 || item.width > 65535 || w > INT32_MAX) return UINTPTR_MAX;
            int index = w > (uintptr_t)c->count ? c->count : (int)w;
            return legacy_insert(c, index, &item) ? (uintptr_t)index : UINTPTR_MAX;
        }
        if (m == 0x1202 && w < (uintptr_t)c->count) { legacy_remove(c, w); return 1; }
        return 0;
    }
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
        if (c->items) free(c->items);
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
    uintptr_t previous = c->selected;
    if (m == 0x201) {
        int r[4], x = (int16_t)l, y = (int16_t)(l >> 16);
        if (!GetClientRect(h, r) || r[2] <= 0 || x < 0 || y < 0 || x >= r[2] || y >= r[3]) return 0;
        if (kind == TRACK_CTL) {
            c->position = c->low + legacy_scale(x, 0, r[2] > 1 ? r[2]-1 : 1, (double)c->high - c->low);
        } else if (kind == SPIN_CTL) {
            legacy_change(c, kind, 0x100, y < r[3]/2 ? 38 : 40, 0);
        } else if (kind == TREE_CTL) {
            int row = y/18;
            for (int i = 0; i < c->count; i++)
                if (legacy_depth(c, i) >= 0 && !row--) {
                    c->selected = c->items[i].id;
                    c->items[i].expanded ^= 1;
                    break;
                }
        }
        InvalidateRect(h, NULL, 0);
        if (kind == TREE_CTL) legacy_selected(h, c, previous, 1);
        return 0;
    }
    if (kind != ANIMATE_CTL && (m >= 0x400 || m == 0x100)) {
        uintptr_t result = legacy_change(c, kind, m, w, l);
        InvalidateRect(h, NULL, 0);
        if (kind == TREE_CTL && m == 0x110b) legacy_selected(h, c, previous, 0);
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
LEGACY_PROC(HEADER_CTL)
LEGACY_PROC(TREE_CTL)
LEGACY_PROC(TRACK_CTL)
LEGACY_PROC(SPIN_CTL)
LEGACY_PROC(HOTKEY_CTL)
#ifdef _M_X64
LEGACY_PROC(ANIMATE_CTL)
#endif
#undef LEGACY_PROC

#ifdef _M_IX86
enum { LIST_GROUP = 1 << 16 }; // apart from the documented ICC_ bits
#include "list_box.h"
#endif
static int legacy_register(u32 groups) {
    static const struct {
        u32 group;
        const u16 *name;
        uintptr_t(LEGACY_CALL *proc)(uintptr_t, u32, uintptr_t, uintptr_t);
    } classes[] = {
        {1, L"SysHeader32", proc_HEADER_CTL},
        {2, L"SysTreeView32", proc_TREE_CTL},
        {4, L"msctls_trackbar32", proc_TRACK_CTL},
        {16, L"msctls_updown32", proc_SPIN_CTL},
        {64, L"msctls_hotkey32", proc_HOTKEY_CTL},
#ifdef _M_IX86
        {LIST_GROUP, L"ListBox", list_proc_w},
#endif
#ifdef _M_X64
        {128, L"SysAnimate32", proc_ANIMATE_CTL},
#endif
    };
#ifdef _M_IX86
    enum { DOUBLE_CLICKS = 8 };
#endif
    static u32 guard, registered;
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
    int ok = 1;
    for (unsigned i = 0; i < sizeof classes / sizeof classes[0]; i++) {
        if (!(classes[i].group & groups & ~registered)) continue;
#ifdef _M_IX86
        u32 wc[12] = {48, 0x4000 | (classes[i].group == LIST_GROUP ? DOUBLE_CLICKS : 0), (u32)classes[i].proc, 0, 8, 0, 0, 0, 16, 0, (u32)classes[i].name, 0};
#else
        uintptr_t wc[10] = {80 | (0x4000ull << 32), (uintptr_t)classes[i].proc, 8ull << 32, 0, 0, 0, 16, 0,
                            (uintptr_t)classes[i].name, 0};
#endif
        if (!RegisterClassExW(wc)) { ok = 0; break; }
        registered |= classes[i].group;
    }
    __atomic_store_n(&guard, 0, __ATOMIC_RELEASE);
    return ok;
}
