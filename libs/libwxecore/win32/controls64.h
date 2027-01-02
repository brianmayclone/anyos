// SPDX-License-Identifier: MIT
// anyUI owns the widgets. The PE process keeps pointer-sized control IDs
// and accessibility properties for the lifetime of the corresponding HWND.
#include "link_notify.h"
#include "button.h"
#include "sibling_order.h"
DISPATCH_IMPORT int WxeControlPixels(uintptr_t, u32, u32, const u32 *);
int WIN(InvalidateRect, 12) InvalidateRect(uintptr_t, const void *, int);
DISPATCH_IMPORT int GetClientRect(uintptr_t, void *);
uintptr_t CreateCompatibleDC(uintptr_t);
uintptr_t CreateCompatibleBitmap(uintptr_t, int, int);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int DeleteDC(uintptr_t);
int DeleteObject(uintptr_t);
u32 *wxe_dc_pixels(uintptr_t, int *, int *, int *);
static int paint_front(uintptr_t, uintptr_t);

static int static_text(const Window64 *b) {
    u32 type = b->style & 31;
    return b->static_control && (type <= 2 || type == 11 || type == 12);
}
static void static_brush(Window64 *, uintptr_t, u32, uintptr_t, u32);

// The owner can replace controls while supplying button pixels or label colors.
static void draw_controls(uintptr_t parent, u32 serial) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Window64 *b = bindings + i;
        if (b->drawing || b->parent != parent || b->tid != me() || !b->h || b->ending) {
            leave();
            continue;
        }
        if (static_text(b)) {
            uintptr_t child = b->h;
            u32 generation = b->serial;
            b->drawing = 1;
            leave();
            static_brush(b, parent, serial, child, generation);
            continue;
        }
        if (!b->owner_button) {
            leave();
            continue;
        }
        DrawItem item = {.type = 4, .id = (u32)b->id, .action = 1, .hwnd = b->h};
        u32 generation = b->serial;
        b->drawing = 1;
        leave();

        if (GetClientRect(item.hwnd, item.rect)) {
            u32 w = item.rect[2], h = item.rect[3];
            if (w && h && w <= 4096 && h <= 4096 && w * h <= 1024 * 1024)
                item.dc = CreateCompatibleDC(0);
            uintptr_t bitmap = item.dc ? CreateCompatibleBitmap(item.dc, w, h) : 0;
            uintptr_t old = bitmap ? SelectObject(item.dc, bitmap) : 0;
            if (old) {
                u32 state = SendMessageW(item.hwnd, 0xf2, 0, 0);
                if (state & 4) item.state |= 1;
                if (state & 8) item.state |= 16;
                if (!IsWindowEnabled(item.hwnd)) item.state |= 4;
                int handled = call_bound(parent, serial, 0x2b, item.id, (uintptr_t)&item) != 0 || paint_front(item.hwnd, item.dc);
                enter();
                int alive = b->serial == generation;
                leave();
                int width, height, pitch;
                u32 *pixels = wxe_dc_pixels(item.dc, &width, &height, &pitch);
                if (alive && handled && pixels && (u32)width == w && (u32)height == h && pitch == width)
                    WxeControlPixels(item.hwnd, w, h, pixels);
                SelectObject(item.dc, old);
            }
            if (item.dc) DeleteDC(item.dc);
            if (bitmap) DeleteObject(bitmap);
        }
        enter();
        if (b->serial == generation)
            b->drawing = 0;
        leave();
    }
}


DISPATCH_IMPORT int WxeRaiseWindow(uintptr_t);
int WIN(BringWindowToTop, 4) BringWindowToTop(uintptr_t h) {
    if (!h || GetWindowThreadProcessId(h, NULL) != me() || !WxeRaiseWindow(h))
        return fail(1400);
    wxe_child_layer(h, 1);
    return 1;
}
int WIN(SetForegroundWindow, 4) SetForegroundWindow(uintptr_t h) {
    if (!h || WxeWindowOwner(h) != me())
        return fail(1400);
    return BringWindowToTop(h);
}

// Called with the queue lock held. Native controls have no PE window proc.
static u32 raw_owner(uintptr_t h) {
    Window64 *b = h ? binding(h) : NULL;
    return b && (!b->proc || b->ending) ? b->tid : WxeWindowOwner(h);
}

static void release_children(uintptr_t h) {
    // The host currently supports one level of controls inside a rebar.
    // A native root or rebar can destroy the whole subtree in one call.
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < WINDOWS; ++i) {
            Window64 *b = &bindings[i];
            if (!b->h || b->proc || b->tid != me())
                continue;
            Window64 *parent = binding(b->parent);
            int grandchild = parent && !parent->proc && parent->parent == h;
            if (pass ? b->h != h && b->parent != h : !grandchild)
                continue;
            discard(b->tid, b->h);
            raw_destroy(b->h);
            release_binding(b);
        }
    }
}

const void *wxe_control_name(int, int);
static uintptr_t remember_control(uintptr_t h, uintptr_t parent, uintptr_t id,
                                  uintptr_t module, u32 style, u32 extended, int owner_button, int edit,
                                  const u16 *class_name) {
    // A control that is no child is a tooltip. It has a number like the others.
    if (!h || (!(style & 0x40000000) && (h < 0x40000000 || h >= 0x7ffe0000)))
        return h;
    enter();
    // Registered classes were already bound before WM_NCCREATE.
    if (binding(h)) {
        leave();
        return h;
    }
    Window64 *b = binding(0);
    if (b) {
        if (!++next_serial)
            ++next_serial;
        *b = (Window64){.h = h, .parent = parent, .id = id, .instance = module,
                        .style = style, .extended = extended, .tid = me(), .serial = next_serial, .drawn = ++highest_layer,
                        .owner_button = owner_button, .edit = edit, .class_name = class_name,
                        .static_control = class_name == wxe_control_name(2, 1)};
    }
    leave();
    if (b) {
        if (owner_button)
            InvalidateRect(parent, NULL, 0);
        return h;
    }
    WxeDestroyWindow(h);
    return fail(8);
}

static int edit_class(uintptr_t cls, int wide) {
    if (cls <= 65535) return cls == 0x81;
    const char *names[] = {"edit", "richedit20a", "richedit20w", "richedit50w"};
    for (unsigned j = 0; j < sizeof names / sizeof *names; ++j) {
        for (unsigned i = 0; ; ++i) {
            unsigned c = wide ? ((const u16 *)cls)[i] : ((const uint8_t *)cls)[i];
            if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != (unsigned)names[j][i]) break;
            if (!c) return 1;
        }
    }
    return 0;
}

static int class_equals(uintptr_t cls, int wide, const char *name) {
    if (cls <= 65535) return 0;
    for (unsigned i = 0; ; ++i) {
        unsigned c = wide ? ((const u16 *)cls)[i] : ((const uint8_t *)cls)[i];
        if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != (unsigned)name[i]) return 0;
        if (!c) return 1;
    }
}

// The desktop draws these controls, so no class of the process names them.
// Programs still tell controls apart by class, e.g. to lay out a dialog.
enum { CONTROL_NAMES = 14 };
#define CONTROL_LIST(X) \
    X("Button") X("Edit") X("Static") X("ListBox") X("ScrollBar") X("ComboBox") /* atoms from 0x80 */ \
    X("RichEdit20A") X("RichEdit20W") X("RICHEDIT50W") \
    X("msctls_progress32") X("SysLink") X("SysTabControl32") X("SysAnimate32") \
    X("tooltips_class32")
#define NAME_W(s) L##s,
#define NAME_A(s) s,
static const u16 *const control_names[] = {CONTROL_LIST(NAME_W)};
static const char *const control_names_a[] = {CONTROL_LIST(NAME_A)};
#undef NAME_W
#undef NAME_A
_Static_assert(sizeof control_names / sizeof *control_names == CONTROL_NAMES, "builtin_class64.h counts them too");

u32 GetObjectType(uintptr_t);
int GetObjectW(uintptr_t, int, void *);
uintptr_t GetStockObject(int);
u32 GetTextColor(uintptr_t);
int wxe_dc_text_color_set(uintptr_t);
u32 GetDCBrushColor(uintptr_t);

static u32 static_argb(u32 rgb) {
    return 0xff000000u | ((rgb & 255) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 255);
}

// WM_CTLCOLORSTATIC can destroy or reparent either window. Only send the
// resolved colors to the desktop, never a brush or a pointer into the PE.
static void static_brush(Window64 *b, uintptr_t parent, u32 serial, uintptr_t child, u32 generation) {
    uintptr_t dc = IsWindowVisible(child) ? CreateCompatibleDC(0) : 0;
    u32 colors[2] = {0, 0};
    if (dc) {
        uintptr_t brush = call_bound(parent, serial, 0x138, dc, child);
        struct { u32 style, color; uintptr_t hatch; } info;
        if (brush && GetObjectType(brush) == 2 && GetObjectW(brush, sizeof info, &info) == sizeof info) {
            if (info.style == 0)
                colors[0] = static_argb(brush == GetStockObject(18) ? GetDCBrushColor(dc) : info.color);
            if (info.style == 0 || (info.style == 1 && wxe_dc_text_color_set(dc)))
                colors[1] = static_argb(GetTextColor(dc));
        }
        DeleteDC(dc);
    }
    enter();
    Window64 *owner = binding(parent);
    int changed = dc && owner && owner->serial == serial && !owner->ending &&
        b->serial == generation && b->parent == parent && !b->ending && static_text(b) &&
        (b->static_colors[0] != colors[0] || b->static_colors[1] != colors[1]);
    leave();
    int sent = changed && WxeControlPixels(child, 2, 1, colors);
    enter();
    if (b->serial == generation) {
        if (sent) __builtin_memcpy(b->static_colors, colors, sizeof colors);
        b->drawing = 0;
    }
    leave();
}

static int control_index(uintptr_t cls, int wide) {
    if (cls <= 65535) return cls >= 0x80 && cls <= 0x85 ? (int)cls - 0x80 : -1;
    for (int i = 0; i < CONTROL_NAMES; ++i) {
        for (unsigned j = 0; ; ++j) {
            unsigned c = wide ? ((const u16 *)cls)[j] : ((const uint8_t *)cls)[j], n = control_names[i][j];
            if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != (n >= 'A' && n <= 'Z' ? n + 32 : n)) break;
            if (!c) return i;
        }
    }
    return -1;
}
static const u16 *control_class(uintptr_t cls, int wide) {
    int i = control_index(cls, wide);
    return i < 0 ? NULL : control_names[i];
}
int wxe_control_index(uintptr_t cls, int wide) { return control_index(cls, wide); }
const void *wxe_control_name(int i, int wide) {
    return wide ? (const void *)control_names[i] : (const void *)control_names_a[i];
}
const u16 *wxe_builtin_name(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    const u16 *name = b ? b->class_name : NULL;
    leave();
    return name;
}

// Document windows of an MDI client, see mdi64.h.
static u32 mdi_atom;
static int register_mdi(void);
static uintptr_t mdi_create(uintptr_t, u32, uintptr_t, const void *, u32, int, int, int, int,
                            uintptr_t, void *, int);

typedef struct {
    void *parameter;
    uintptr_t module, menu, parent;
    int height, width, y, x;
    u32 style;
    const void *title;
    uintptr_t cls;
    u32 extended;
} CreateData;
_Static_assert(sizeof(CreateData) == 80, "CREATESTRUCT");
// Classes of the program were announced ahead of their first message. The
// desktop's own controls send none, so the end of their creation is as good.
static uintptr_t announce_control(uintptr_t h, const CreateData *data) {
    enter();
    Window64 *b = binding(h);
    int own = b && b->proc;
    leave();
    if (own || !creation_refused(h, data)) return h;
    WxeDestroyWindow(h);
    enter();
    if ((b = binding(h))) *b = (Window64){0};
    leave();
    return 0;
}

#include "derived64.h"
#include "static_box.h"
static void register_named(uintptr_t name, int wide);
static uintptr_t make_carrier(uintptr_t parent, u32 style);
static uintptr_t settle_carrier(uintptr_t h, uintptr_t parent, uintptr_t carrier);

// The window that has this number now, 0 for none of this program.
static u32 window_serial(uintptr_t h) {
    enter();
    const Window64 *b = h ? binding(h) : NULL;
    u32 serial = b ? b->serial : 0;
    leave();
    return serial;
}
int WIN(DestroyWindow, 4) DestroyWindow(uintptr_t);
// Another thread can end the parent while a child is created, and a new window
// gets the number at once. The child does not belong to that one.
DISPATCH_IMPORT int WxeSetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);
static uintptr_t keep_parent(uintptr_t h, uintptr_t parent, u32 serial) {
    if (!h || !serial || window_serial(parent) == serial) return h;
    DestroyWindow(h);
    return fail(1400);
}

#define CREATE_CONTROL(S) \
    DISPATCH_IMPORT uintptr_t WxeCreateWindowEx##S(u32, uintptr_t, const void *, u32, int, int, \
                                                   int, int, uintptr_t, uintptr_t, uintptr_t, void *); \
    __declspec(dllexport) uintptr_t CreateWindowEx##S(u32 ex, uintptr_t cls, const void *title, \
            u32 style, int x, int y, int w, int height, uintptr_t parent, uintptr_t id, \
            uintptr_t module, void *parameter) { \
        if (class_equals(cls, #S[0] == 'W', "mdiclient")) register_mdi(); \
        if (cls == 0x83 || cls == 0x84) cls = (uintptr_t)wxe_control_name((int)cls - 0x80, #S[0] == 'W'); \
        register_named(cls, #S[0] == 'W'); /* drawn in the process, unlike the other controls */ \
        if (control_index(cls, #S[0] == 'W') == 2 && own_static_box(style, title, #S[0] == 'W')) { \
            register_named((uintptr_t)L"WxeStatic", 1); \
            cls = #S[0] == 'W' ? (uintptr_t)L"WxeStatic" : (uintptr_t)"WxeStatic"; \
        } \
        if (ex & 0x40) \
            return mdi_create(parent, ex, cls, title, style, x, y, w, height, module, parameter, #S[0] == 'W'); \
        u32 above = style & 0x40000000 ? window_serial(parent) : 0; \
        uintptr_t carrier = make_carrier(parent, style), asked = cls; \
        Derived own = derived_class(cls, #S[0] == 'W', module, style); \
        if (own.base >= 0) cls = (uintptr_t)wxe_control_name(own.base, #S[0] == 'W'); \
        uintptr_t h = WxeCreateWindowEx##S(ex, cls, title, style, x, y, w, height, \
                                           carrier ? carrier : parent, id, module, parameter); \
        h = remember_control(h, parent, id, module, style, ex, \
            h && (style & 0x4000000f) == 0x4000000b && is_button(cls, #S[0] == 'W'), \
            h && (style & 0x40000000) && edit_class(cls, #S[0] == 'W'), \
            h ? control_class(cls, #S[0] == 'W') : NULL); \
        if (carrier) h = settle_carrier(h, parent, carrier); \
        h = keep_parent(h, parent, above); \
        if (!h) return h; \
        if (wxe_starts_behind(h, style)) { \
            if (WxeSetWindowPos(h, 1, 0, 0, 0, 0, 0x17 | SWP_BEHIND_SIBLINGS)) wxe_child_layer(h, 0); \
        } \
        const CreateData data = {parameter, module, id, parent, height, w, y, x, style, title, asked, ex}; \
        if (own.base < 0 && derived_class(asked, #S[0] == 'W', module, style).base >= 0) { \
            /* The first window of the class told us what it is. Replace it. */ \
            DestroyWindow(h); \
            return CreateWindowEx##S(ex, asked, title, style, x, y, w, height, parent, id, module, parameter); \
        } \
        if (__atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) h = announce_control(h, &data); \
        return h && own.base >= 0 ? start_derived(h, &own, &data) : h; \
    }
CREATE_CONTROL(A)
CREATE_CONTROL(W)
#undef CREATE_CONTROL

static uintptr_t make_carrier(uintptr_t parent, u32 style) {
    if (!(style & 0x40000000) || parent < 0x7ffe0000 || parent == UINTPTR_MAX - 2) return 0;
    enter();
    Window64 *b = binding(parent);
    // A message-only window, or a hidden popup of no size: neither has pixels.
    u32 serial = b && b->tid == me() ? b->serial : 0;
    leave();
    if (!serial) return 0;
    uintptr_t carrier = WxeCreateWindowExW(0, (uintptr_t)L"Static", L"", 0x80000000u, 0, 0, 1, 1, 0, 0, 0, NULL);
    enter();
    b = binding(parent);
    if (b && b->serial == serial) b->carrying = carrier;
    leave();
    return carrier;
}
static uintptr_t settle_carrier(uintptr_t h, uintptr_t parent, uintptr_t carrier) {
    enter();
    Window64 *b = binding(parent);
    if (b && b->carrying == carrier) b->carrying = 0;
    b = h ? binding(h) : NULL;
    if (b) {
        b->carrier = carrier;
        b->reparented = 1; // its native host does not go with the parent
    }
    leave();
    if (!b) WxeDestroyWindow(carrier);
    return b ? h : 0;
}

DISPATCH_IMPORT uintptr_t WxeSendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT uintptr_t WxeSendMessageA(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT int WxeControlFont(uintptr_t, int);
int wxe_font_height(uintptr_t);

DISPATCH_IMPORT u32 GetSysColor(int);
int SaveDC(uintptr_t);
int RestoreDC(uintptr_t, int);
int IntersectClipRect(uintptr_t, int, int, int, int);
u32 SetBkColor(uintptr_t, u32);
u32 SetTextColor(uintptr_t, u32);
u32 SetTextAlign(uintptr_t, u32);
int SetBkMode(uintptr_t, int);
int ExtTextOutW(uintptr_t, int, int, unsigned, const void *, const u16 *, unsigned, const int *);
int DrawTextW(uintptr_t, const u16 *, int, void *, unsigned);

uintptr_t GetStockObject(int);
u32 GetDpiForWindow(uintptr_t);
#include "control_measure.h"

// BCM_GETIDEALSIZE for single-line text buttons. Read the original caption
// from the widget host without dispatching another subclass message.
static int button_ideal_size(uintptr_t h, uintptr_t font, u32 style, int *size) {
    u32 kind = style & 15;
    int choice = (kind >= 2 && kind <= 6) || kind == 9;
    if (!size || (style & 0x20c0) || (kind > 6 && kind != 9)) return 0;
    int length = WxeNativeTextLengthW(h);
    if (length < 0 || length > 4096) return 0;
    u16 *text = malloc((length + 1) * sizeof *text);
    if (!text) return 0;
    int count = WxeNativeGetTextW(h, text, length + 1);
    if (count != length) { free(text); return 0; }
    // A single ampersand marks a mnemonic. A pair displays one ampersand.
    int n = 0;
    for (int i = 0; i < count; ++i) {
        if (text[i] == '&' && ++i == count) break;
        text[n++] = text[i];
    }
    text[n] = 0;
    int height;
    int width = text_width(font, n ? text : L"Ag", &height);
    free(text);
    if (height <= 0 || width <= 0) return 0;
    // Match anyUI's choice indicator and push button caption padding.
    int dpi = (int)GetDpiForWindow(h);
    if (dpi <= 0) dpi = 96;
    int indicator = (20 * dpi + 48) / 96;
    size[0] = (n ? width : 0) + ((choice ? 28 : 34) * dpi + 48) / 96;
    size[1] = choice ? (height < indicator ? indicator : height) : height + (8 * dpi + 48) / 96;
    return 1;
}

// WM_PRINT uses the caller's HDC, including its mapping and clip. Query the
// native edit for its current text without exposing the HDC to the host.
static void print_edit(uintptr_t h, uintptr_t dc, u32 flags, u32 style, uintptr_t font) {
    int r[4];
    if (!dc || !(flags & 12) || ((flags & 1) && !IsWindowVisible(h)) ||
        !GetClientRect(h, r) || r[2] <= 0 || r[3] <= 0) return;
    int level = SaveDC(dc);
    if (!level) return;
    if (IntersectClipRect(dc, 0, 0, r[2], r[3]) == 2) {
        int disabled = !!(style & 0x08000000);
        SetBkColor(dc, GetSysColor(disabled || (style & 0x800) ? 15 : 5));
        ExtTextOutW(dc, 0, 0, 2, r, NULL, 0, NULL);
        if (flags & 4) {
            // Bound the viewport copy to the GDI text request limit.
            u16 *text = malloc(4097 * sizeof *text);
            uintptr_t count = text ? WxeSendMessageW(h, 13, 4097, (uintptr_t)text) : 0;
            if (count && count <= 4096) {
                if (style & 32)
                    for (uintptr_t i = 0; i < count; ++i) text[i] = 0x2022;
                if (font) SelectObject(dc, font);
                SetTextColor(dc, GetSysColor(disabled ? 17 : 8));
                SetBkMode(dc, 1);
                SetTextAlign(dc, 0);
                unsigned format = 0x800 | (style & 3) | ((style & 4) ? 0x10 : 0x24);
                DrawTextW(dc, text, (int)count, r, format);
            }
            if (text) free(text);
        }
    }
    RestoreDC(dc, level);
}

#include "static_image64.h"

typedef Window64 SendBinding;
static SendBinding *send_binding(uintptr_t h) { return binding(h); }
#include "sent.h"

// HFONT is local to the PE. Keep its full value for WM_GETFONT and send
// only its resolved logical height to the native host. Registered window
// procedures and the edit-stream callback retain their usual dispatch.
int WIN(SetWindowPos, 28) SetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);
int WIN(ShowWindow, 8) ShowWindow(uintptr_t, int);
int WIN(RedrawWindow, 16) RedrawWindow(uintptr_t, const int *, uintptr_t, u32);
int WIN(EnableWindow, 8) EnableWindow(uintptr_t, int);
int WIN(DestroyWindow, 4) DestroyWindow(uintptr_t);
int wxe_departing(uintptr_t);
static uintptr_t deliver_control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    if (h) {
        enter();
        Window64 *b = binding(h);
        if (b && b->tid != me()) {
            u32 serial = b->serial;
            leave();
            return send_to_owner((WinMessage){.h = h, .msg = m, .w = w, .l = l}, wide, serial);
        }
        if (b && m == END_WINDOW) {
            int same = b->serial == (u32)w; // the number can belong to a new window already
            leave();
            // Its thread may be ending it already, and answers this meanwhile.
            return same && (wxe_departing(h) || DestroyWindow(h));
        }
        if (b && m >= PLACE_WINDOW && m <= ENABLE_CONTROL) {
            leave();
            if (m == ENABLE_CONTROL) return EnableWindow(h, (int)w);
            if (m == REDRAW_WINDOW) {
                const RedrawRequest *r = (const RedrawRequest *)l;
                return r ? RedrawWindow(h, r->rect, r->region, r->flags) : 0;
            }
            if (m == SHOW_WINDOW) return ShowWindow(h, (int)w);
            const WindowPos64 *p = (const WindowPos64 *)l;
            return p ? SetWindowPos(h, p->after, p->x, p->y, p->w, p->h, p->flags & ~0x4000u) : 0;
        }
        if (b && __atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) {
            u32 serial = b->serial;
            leave();
            struct { uintptr_t l, w; u32 msg; uintptr_t hwnd; } cwp = {l, w, m, h};
            run_hook(CALL_HOOK, 0, 1, (uintptr_t)&cwp);
            enter();
            b = binding(h);
            if (!b || b->serial != serial) {
                leave();
                return 0;
            }
        }
        if (b && !b->proc && b->front) {
            u32 serial = b->serial;
            leave();
            return call_bound(h, serial, m, w, l);
        }
        leave();
    }
    return native_message(h, m, w, l, wide);
}
#include "edit_stream.h"
// The control itself, behind any procedure of the program.
static uintptr_t native_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    if (h) {
        enter();
        Window64 *b = binding(h);
        if (m == 0x1601 && b && !b->proc && b->class_name == control_names[0]) {
            uintptr_t font = b->font;
            u32 style = b->style;
            leave();
            return button_ideal_size(h, font, style, (int *)l);
        }
        // EM_STREAMIN with SF_RTF. Leave text streams and EM_STREAMOUT
        // on the existing path. The callback may itself send messages.
        if (m == 0x449 && w == 2 && b && !b->proc && b->edit && b->tid == me()
            && b->class_name && b->class_name != control_names[1]) {
            u32 serial = b->serial;
            leave();
            EditStream *stream = (EditStream *)l;
            int units = edit_stream_in(h, 2, stream);
            if ((!stream || stream->error) && window_serial(h) == serial)
                WxeEditLoadFailed(h);
            return units;
        }
        // The native host handles tab traversal, but GWL_STYLE lives here.
        if (m == 0xf1 && w <= 1 && b && b->tid == me() && !b->proc &&
            (b->style & 15) == 9 && is_button((uintptr_t)b->class_name, 1))
            b->style = (b->style & ~0x10000u) | ((u32)w << 16);
        if (b && !b->proc && b->edit && (m == 0x317 || m == 0x318)) {
            uintptr_t font = b->font;
            u32 style = b->style;
            leave();
            print_edit(h, w, m == 0x318 ? 4 : (u32)l, style, font);
            return 0;
        }
        if (b && !b->proc && (m == 0x30 || m == 0x31)) {
            uintptr_t font = b->font;
            u32 serial = b->serial;
            leave();
            if (m == 0x31)
                return font;
            int height = wxe_font_height(w);
            if (height && WxeControlFont(h, height)) {
                enter();
                if (b->serial == serial)
                    b->font = w;
                leave();
            }
            return 0;
        }
        if (b && !b->proc && m >= 0x170 && m <= 0x173) {
            u32 style = b->style & 31;
            uintptr_t image = b->image;
            leave();
            // STM_SETICON and STM_GETICON are the older pair for icons.
            u32 kind = m < 0x172 ? 1 : (u32)w;
            if (style != (kind == 0 ? 14u : 3u) || kind > 2) return 0;
            if (m & 1) return image;
            return set_static_image(h, m == 0x170 ? w : l, 0) ? image : 0;
        }
        if (b && b->proc && b->ending && b->tid == me()) {
            // The native surface is gone already. The window answers until
            // WM_NCDESTROY, so its parent can still ask while it ends.
            u32 serial = b->serial;
            leave();
            return call_bound(h, serial, m, w, l);
        }
        int local = b || raw_owner(h), edit = b && !b->proc && b->edit;
        leave();
        uintptr_t result;
        if (edit && wxe_edit_line_message(h, m, w, l, wide, &result)) return result;
        PeerInfo peer;
        if (!local && peer_info(h, &peer))
            return peer_send((WinMessage){.h = h, .msg = m, .w = w, .l = l}, wide, 0, UINT32_MAX, NULL);
    }
    return wide ? WxeSendMessageW(h, m, w, l) : WxeSendMessageA(h, m, w, l);
}
static uintptr_t control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    u32 previous = input_device(0);
    uintptr_t result = deliver_control_message(h, m, w, l, wide);
    if (h && __atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) {
        const struct { uintptr_t result, l, w; u32 msg; uintptr_t hwnd; } info = {result, l, w, m, h};
        enter();
        Window64 *b = binding(h);
        int own = b && b->tid == me();
        leave();
        if (own) run_hook(RETURN_HOOK, 0, 1, (uintptr_t)&info);
    }
    input_device(previous);
    return result;
}
typedef struct {
    u32 msg;
    uintptr_t w, l;
    int wide, ok;
} NotifyCall;

static int notify_window(uintptr_t h, intptr_t data) {
    NotifyCall *n = (NotifyCall *)data;
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b ? b->serial : 0, owner = b ? b->tid : 0;
    leave();
    PeerInfo peer;
    if (!owner && peer_info(h, &peer))
        n->ok = peer_send((WinMessage){.h = h, .msg = n->msg, .w = n->w, .l = n->l},
                          n->wide, PEER_POSTED | PEER_NOTIFY, 0, NULL) != 0;
    else if (!owner) n->ok = fail(1400);
    else if (owner == me()) control_message(h, n->msg, n->w, n->l, n->wide);
    else if (!queue_send((WinMessage){.h = h, .msg = n->msg, .w = n->w, .l = n->l},
                         n->wide, serial, 1))
        n->ok = 0;
    return 1;
}

#include "power_notify.h"
static int notify_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    if (power_message(h, m, w)) return power_deliver((u32)w, wide);
    // System messages carrying caller-owned buffers cannot outlive this call.
    switch (m) {
    case 1: case 0x0c: case 0x0d: case 0x1a: case 0x1b: case 0x24:
    case 0x2b: case 0x2c: case 0x2d: case 0x39: case 0x46: case 0x47:
    case 0x4a: case 0x4e: case 0x53: case 0x7c: case 0x7d: case 0x81:
    case 0x83: case 0x214: case 0x216: case 0x2e0:
        return fail(1159);
    }
    NotifyCall call = {m, w, l, wide, 1};
    if (h == 0xffff)
        return EnumWindows(notify_window, (intptr_t)&call) && call.ok;
    notify_window(h, (intptr_t)&call);
    return call.ok;
}
int WIN(SendNotifyMessageW, 16) SendNotifyMessageW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return notify_message(h, m, w, l, 1);
}
int WIN(SendNotifyMessageA, 16) SendNotifyMessageA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return notify_message(h, m, w, l, 0);
}

uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    if (power_message(h, m, w)) return power_deliver((u32)w, 1);
    return control_message(h, m, w, l, 1);
}
#include "list_ansi64.h"
uintptr_t WIN(SendMessageA, 16) SendMessageA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    uintptr_t result;
    if (list_ansi_message(h, m, w, l, &result)) return result;
    if (power_message(h, m, w)) return power_deliver((u32)w, 0);
    return control_message(h, m, w, l, 0);
}

DISPATCH_IMPORT int GetWindowRect(uintptr_t, void *);
DISPATCH_IMPORT int WxeSetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);
// Geometry and visibility belong to the thread of the window. Requests from
// other threads and processes are carried out there, as part of its loop.
// False if the caller has to act itself.
static int by_owner(uintptr_t h, u32 request, uintptr_t w, const WindowPos64 *place, int *result) {
    if (h < 2 || h >= 0x7ffe0000) return 0;
    enter();
    Window64 *b = binding(h);
    u32 tid = b ? b->tid : raw_owner(h);
    leave();
    // The kernel shows and moves top-level windows for every thread.
    if (tid && (tid == me() || (h < 0x40000000 && (!place || place->flags & 1)))) return 0;
    PeerInfo peer;
    if (!tid && !peer_info(h, &peer)) return 0;
    WinMessage m = {.h = h, .msg = request, .w = w, .l = (uintptr_t)place};
    if (!tid && place && place->flags & 0x4000) // SWP_ASYNCWINDOWPOS
        *result = peer_send(m, 1, PEER_POSTED | PEER_NOTIFY, 0, NULL) != 0;
    else
        *result = (int)control_message(h, request, w, m.l, 1);
    return 1;
}

static u32 child_serial(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->tid == me() && (b->proc ? b->child_of != 0 : b->front != 0) ? b->serial : 0;
    leave();
    return serial;
}

// A top-level window hears of its position as well, and gets WM_MOVE and WM_SIZE from it.
static u32 root_serial(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && !child_parent(b) && b->proc && b->tid == me() ? b->serial : 0;
    leave();
    return serial;
}

// DefWindowProc derives WM_SIZE and WM_MOVE from WM_WINDOWPOSCHANGED.
// A subclass consuming the latter must be able to suppress both.
static void window_placed(uintptr_t h, uintptr_t data) {
    u32 serial = child_serial(h);
    if (!data) return;
    if (!serial) {
        // Also while the window is hidden: Qt keeps the position from this
        // message and puts the window back there with its next size.
        const WindowPos64 *root = (const WindowPos64 *)data;
        if (root->hwnd != h) return;
        const u32 changes = root->flags; // the program may end the window meanwhile
        int origin[2] = {0, 0};
        if (!(changes & 2) && (serial = root_serial(h)) && ClientToScreen(h, origin))
            call_bound(h, serial, 3, 0, (u16)origin[0] | (u32)(u16)origin[1] << 16);
        u32 state, size;
        if (!(changes & 1) && (serial = root_serial(h)) && size_changed(h, &state, &size))
            call_bound(h, serial, 5, state, size);
        return;
    }
    WindowPos64 p = *(const WindowPos64 *)data;
    if (p.hwnd != h) return;
    if (!(p.flags & 1)) // SIZE_MAXIMIZED for a zoomed document window
        call_bound(h, serial, 5, IsZoomed(h) ? 2 : 0, (u16)p.w | (u32)(u16)p.h << 16);
    if (!(p.flags & 2))
        call_bound(h, serial, 3, 0, (u16)p.x | (u32)(u16)p.y << 16);
}
#include "moved_order64.h"
int WIN(SetWindowPos, 28) SetWindowPos(uintptr_t h, uintptr_t after, int x, int y, int w, int height, u32 flags) {
    u32 serial = child_serial(h);
    WindowPos64 p = {h, after, x, y, w, height, flags};
    int done;
    if (!serial && by_owner(h, PLACE_WINDOW, 0, &p, &done)) return done;
    if (!serial) serial = root_serial(h);
    if (serial && !(flags & 0x400)) { // SWP_NOSENDCHANGING
        call_bound(h, serial, 0x46, 0, (uintptr_t)&p);
        if (child_serial(h) != serial && root_serial(h) != serial) return fail(1400);
        p.hwnd = h;
    }
    // Compare the actual bounds after WM_WINDOWPOSCHANGING has had a
    // chance to edit the request. Reentrant layout often asks for the
    // current geometry again, which must not generate another WM_SIZE.
    u32 before[4], after_rect[4];
    int measured = serial && GetWindowRect(h, before);
    // The private layout bit never appears in WM_WINDOWPOSCHANGING or
    // WM_WINDOWPOSCHANGED. The kernel checks the requested monitor bounds.
    enter();
    Window64 *window = h ? binding(h) : NULL;
    int popup = window && (window->style & 0xc0c00000u) == 0x80000000u;
    u32 root = window && !child_parent(window) && window->tid == me() ? window->serial : 0;
    u32 style = root ? window->style : 0;
    // Coming back from a popup without a frame, which may cover the monitor,
    // the frame can only be measured in its new place.
    int measure_later = root && (window->framed & 0xc00000u) != 0xc00000u;
    leave();
    if (root && (p.flags & 0x20)) { // SWP_FRAMECHANGED
        apply_style(h);
        if (!measure_later) client_frame(h, root, style);
    }
    uintptr_t place = p.after;
    u32 native = p.flags;
    native_place(h, &place, &native);
    u32 layout = wxe_child_layout(h, place, native) | (popup ? 0x80000000u : 0);
    int result = WxeSetWindowPos(h, place, p.x, p.y, p.w, p.h, layout);
    if (result && layout & SWP_BEHIND_SIBLINGS) wxe_child_layer(h, 0);
    if (result && layout & SWP_ABOVE_SIBLINGS) wxe_child_layer(h, 1);
    if (result && measure_later && (p.flags & 0x20)) client_frame(h, root, style);
    if (result && serial) {
        if (measured && GetWindowRect(h, after_rect)) {
            if (before[0] == after_rect[0] && before[1] == after_rect[1])
                p.flags |= 2; // SWP_NOMOVE
            if (before[2] - before[0] == after_rect[2] - after_rect[0] &&
                before[3] - before[1] == after_rect[3] - after_rect[1])
                p.flags |= 1; // SWP_NOSIZE
            if ((p.flags & 7) == 7 && !(p.flags & 0xe0))
                return result; // No geometry, z-order, frame or visibility change.
            if (root) { // The desktop may have limited the size.
                p.x = (int)after_rect[0], p.y = (int)after_rect[1];
                p.w = (int)(after_rect[2] - after_rect[0]), p.h = (int)(after_rect[3] - after_rect[1]);
                enter();
                window = binding(h);
                if (window && window->serial == serial)
                    for (int i = 0; i < 4; ++i) window->told[i] = (int)after_rect[i];
                leave();
            }
        }
        call_bound(h, serial, 0x47, 0, (uintptr_t)&p);
    }
    return result;
}
int WIN(MoveWindow, 24) MoveWindow(uintptr_t h, int x, int y, int w, int height, int repaint) {
    return SetWindowPos(h, 0, x, y, w, height, repaint ? 0x14 : 0x1c);
}

// A batch is owned by its creating UI thread. Resolve stored HWNDs again
// at commit so handle reuse cannot apply a stale placement to a new child.
typedef struct {
    uintptr_t hwnd, after;
    int x, y, w, h;
    u32 flags, serial;
} Placement;
typedef struct {
    uintptr_t handle;
    u32 tid, count;
    Placement items[WINDOWS];
} PositionBatch;
static PositionBatch *positions[32];
static u32 position_generation;
static PositionBatch *position_batch(uintptr_t handle, u32 tid) {
    PositionBatch *b = positions[handle % 32];
    return b && b->handle == handle && b->tid == tid ? b : NULL;
}
static void release_positions(u32 tid) {
    for (unsigned i = 0; i < 32; ++i) {
        if (positions[i] && positions[i]->tid == tid) {
            free(positions[i]);
            positions[i] = NULL;
        }
    }
}
uintptr_t WIN(BeginDeferWindowPos, 4) BeginDeferWindowPos(int count) {
    if (count < 0 || count > WINDOWS)
        return fail(87);
    if (!ensure_queue())
        return fail(8);
    PositionBatch *b = malloc(sizeof *b);
    if (!b)
        return fail(8);
    u32 tid = me();
    enter();
    for (unsigned i = 0; i < 32; ++i) {
        if (!positions[i]) {
            uintptr_t h = 0x6e000000u | ((++position_generation & 0x7ffffu) << 5) | i;
            b->handle = h;
            b->tid = tid;
            b->count = 0;
            positions[i] = b;
            leave();
            return h;
        }
    }
    leave();
    free(b);
    return fail(8);
}
uintptr_t WIN(DeferWindowPos, 32)
    DeferWindowPos(uintptr_t handle, uintptr_t hwnd, uintptr_t after, int x, int y, int w, int h, u32 flags) {
    u32 tid = me();
    enter();
    PositionBatch *b = position_batch(handle, tid);
    if (!b) {
        leave();
        return fail(6);
    }
    Window64 *window = hwnd ? binding(hwnd) : NULL;
    if (!window || window->tid != tid || b->count == WINDOWS) {
        positions[handle % 32] = NULL;
        leave();
        free(b);
        return fail(1400);
    }
    b->items[b->count++] = (Placement){hwnd, after, x, y, w, h, flags, window->serial};
    leave();
    return handle;
}
int WIN(EndDeferWindowPos, 4) EndDeferWindowPos(uintptr_t handle) {
    u32 tid = me();
    enter();
    PositionBatch *b = position_batch(handle, tid);
    if (!b) {
        leave();
        return fail(6);
    }
    positions[handle % 32] = NULL;
    leave();
    int ok = 1;
    for (u32 i = 0; ok && i < b->count; ++i) {
        Placement *p = b->items + i;
        enter();
        Window64 *window = binding(p->hwnd);
        int valid = window && window->serial == p->serial && window->tid == tid;
        leave();
        ok = valid ? SetWindowPos(p->hwnd, p->after, p->x, p->y, p->w, p->h, p->flags) : fail(1400);
    }
    free(b);
    return ok;
}

int WIN(GetAutoRotationState, 4) GetAutoRotationState(u32 *state) {
    if (!state) return fail(87);
    // The WXE desktop has no orientation sensor or automatic rotation.
    *state = 0x10 | 0x20; // AR_NOSENSOR | AR_NOT_SUPPORTED
    return 1;
}

DISPATCH_IMPORT int ClientToScreen(uintptr_t, void *);

u32 WIN(GetScaleFactorForMonitor, 8) GetScaleFactorForMonitor(uintptr_t monitor, int *percent) {
    u32 GetDpiForMonitor(uintptr_t, int, u32 *, u32 *);
    u32 x, y;
    if (!percent) return 0x80070057;
    u32 hr = GetDpiForMonitor(monitor, 0, &x, &y);
    if (!hr) *percent = (int)((x * 100 + 48) / 96);
    return hr;
}
#include "placement.h"
int WIN(GetWindowPlacement, 8) GetWindowPlacement(uintptr_t h, Placement64 *placement) {
    if (!placement || placement->length != sizeof(*placement))
        return fail(87);
    int r[4];
    if (!GetWindowRect(h, r)) {
        enter();
        Window64 *b = h ? binding(h) : NULL;
        int saved = b && b->destroying.length;
        if (saved) *placement = b->destroying;
        leave();
        return saved ? 1 : fail(1400);
    }
    int zoomed = IsZoomed(h);
    if (zoomed) { // rcNormalPosition is the place after a restore.
        enter();
        Window64 *b = binding(h);
        if (b && b->popup_restore[2] > b->popup_restore[0]) __builtin_memcpy(r, b->popup_restore, sizeof r);
        leave();
    }
    placement_from_screen(h, r);
    *placement = (Placement64){sizeof(*placement), 0, zoomed ? 3 : IsWindowVisible(h) ? 1 : 0,
                               -1, -1, -1, -1, r[0], r[1], r[2], r[3]};
    return 1;
}
// The native thunk detaches the surface before dispatching WM_DESTROY.
// Preserve the final placement until WM_NCDESTROY releases this binding.
// Children that other threads created go with the window as well. Their threads
// end them, after the window itself has heard WM_DESTROY. DestroyWindow returns
// when they are done. A thread that waits for this one instead of its messages
// gets the request later, so nobody waits forever.
enum { END_PATIENCE_MS = 1000 };
static int child_locked(uintptr_t, uintptr_t);
int WIN(SendNotifyMessageW, 16) SendNotifyMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
uintptr_t WIN(SendMessageTimeoutW, 28) SendMessageTimeoutW(uintptr_t, u32, uintptr_t, uintptr_t, u32, u32, uintptr_t *);
__attribute__((noinline)) static void end_children_elsewhere(uintptr_t h) {
    uintptr_t found[WINDOWS];
    u32 serials[WINDOWS];
    unsigned count = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        const Window64 *b = &bindings[i];
        if (!b->h || !b->proc || b->tid == me() || !child_locked(h, b->h)) continue;
        const Window64 *up = binding(child_parent(b));
        if (!up || up->tid == b->tid) continue; // only the uppermost one of its thread
        serials[count] = b->serial;
        found[count++] = b->h;
    }
    leave();
    for (unsigned i = 0; i < count; ++i)
        if (!SendMessageTimeoutW(found[i], END_WINDOW, serials[i], 0, 0, END_PATIENCE_MS, NULL))
            SendNotifyMessageW(found[i], END_WINDOW, serials[i], 0);
}
// A control of the desktop has no procedure that would tell the windows inside
// of it. They end one by one before it does.
static void end_inside_control(uintptr_t h) {
    for (uintptr_t last = 0;;) {
        uintptr_t child = 0;
        enter();
        const Window64 *own = binding(h);
        if (!own || !own->proc)
            for (unsigned i = 0; i < WINDOWS && !child; ++i)
                if (bindings[i].proc && bindings[i].tid == me() && bindings[i].child_of == h) child = bindings[i].h;
        leave();
        if (!child || child == last || !DestroyWindow(child)) return;
        last = child;
    }
}
int WIN(DestroyWindow, 4) DestroyWindow(uintptr_t h) {
    if (wxe_departing(h)) return wxe_end_early(h); // from a WM_DESTROY of this tree
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->proc && b->tid == me() && !b->destroying.length ? b->serial : 0;
    // finish_window ends the carrier of a window with a procedure.
    uintptr_t carrier = b && !b->proc && b->tid == me() ? b->carrier : 0;
    leave();
    if (h && IsWindow(h) && run_hook(CBT_HOOK, CBT_DESTROY, h, 0)) return 0;
    if (h && GetWindowThreadProcessId(h, NULL) == me()) end_inside_control(h);
    Placement64 last = {.length = sizeof last};
    if (serial && GetWindowPlacement(h, &last)) {
        enter();
        if (b->serial == serial) b->destroying = last;
        leave();
    }
    uintptr_t tree[WINDOWS];
    unsigned windows = serial ? wxe_end_tree(h, tree) : 0;
    if (!serial) end_front(h);
    int ok = WxeDestroyWindow(h);
    wxe_end_done(tree, windows);
    int gone = ok && !number_reused(h, serial);
    if (gone) wxe_gdi_destroy(h);
    enter();
    if (serial && b->serial == serial) b->destroying.length = 0;
    if (gone) {
        raw_destroy(h);
        release_children(h);
    }
    leave();
    if (gone && carrier) WxeDestroyWindow(carrier);
    return ok;
}

int WIN(SetWindowPlacement, 8) SetWindowPlacement(uintptr_t h, const Placement64 *p) {
    if (!p || p->length != sizeof(*p))
        return fail(87);
    int64_t width = (int64_t)p->right - p->left, height = (int64_t)p->bottom - p->top;
    if (width <= 0 || height <= 0 || width > INT32_MAX || height > INT32_MAX)
        return fail(87);
    int at[2] = {p->left, p->top};
    placement_to_screen(h, at);
    if (p->show == 3) {
        // A window that is maximized already keeps its size.
        if (!IsZoomed(h) && !SetWindowPos(h, 0, at[0], at[1], (int)width, (int)height, 0x14)) return 0;
        if (!IsWindow(h)) return fail(1400);
        ShowWindow(h, 3);
        return 1;
    }
    // Do not silently convert minimized or asynchronous placement into an
    // ordinary resize. All supported modes use the native host.
    if (p->flags || (p->show != 0 && p->show != 1 && p->show != 4 && p->show != 5 &&
                     p->show != 8 && p->show != 9 && p->show != 10))
        return fail(50);
    if (!SetWindowPos(h, 0, at[0], at[1], (int)width, (int)height, 0x14)) return 0;
    if (!IsWindow(h)) return fail(1400);
    // Showing it this way for the first time tells the program as usual.
    ShowWindow(h, (int)p->show);
    return 1;
}
