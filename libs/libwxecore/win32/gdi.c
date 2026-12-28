// SPDX-License-Identifier: MIT
// PE32 GDI objects and per-thread window surfaces.
#include "runtime.h"
#include "dib_mirror.h"
#include "../gdi_raster.h"

void *malloc(size_t);
void free(void *);

int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

// CHARSETINFO contains two DWORDs followed by FONTSIGNATURE (4+2 DWORDs).
// The source is an integer except for TCI_SRCFONTSIG, which points at fsCsb.
int WIN(TranslateCharsetInfo, 12) TranslateCharsetInfo(u32 src, u32 *out, u32 flags) {
    static const struct { u16 charset, page, bit; } encodings[] = {
        {0, 1252, 0}, {238, 1250, 1}, {204, 1251, 2}, {161, 1253, 3},
        {162, 1254, 4}, {177, 1255, 5}, {178, 1256, 6}, {186, 1257, 7},
        {163, 1258, 8}, {222, 874, 16}, {128, 932, 17}, {134, 936, 18},
        {129, 949, 19}, {136, 950, 20}, {130, 1361, 21}, {2, 42, 31}
    };
    if (!out || (flags != 1 && flags != 2 && flags != 4) || (flags == 4 && !src)) {
        SetLastError(87);
        return 0;
    }
    u32 value = flags == 4 ? *(const u32 *)src : src;
    for (unsigned i = 0; i < sizeof encodings / sizeof encodings[0]; ++i) {
        u32 mask = 1u << encodings[i].bit;
        if (flags == 4 ? !(value & mask)
                       : value != (flags == 1 ? encodings[i].charset : encodings[i].page))
            continue;
        __builtin_memset(out, 0, 8 * sizeof(u32));
        out[0] = encodings[i].charset;
        out[1] = encodings[i].page;
        out[6] = mask;
        return 1;
    }
    return 0;
}

u32 WIN(GetSysColor, 4) GetSysColor(int index) {
    return wxe_call(0x157, (u32)index, 0, 0, 0);
}

// Each GetDC has independent selection and colour state. A serial in the
// handle prevents a released context from referring to the next occupant.
enum { DC_BASE = 0x5d000000, STOCK = 0x5c000000, DEFAULT_BITMAP = STOCK + 20 };
#include "../clip_hole.h"
// Save drawing attributes and selections, never the surface or paint lifetime.
typedef struct {
    u32 font, brush, pen, bitmap, text, background, dc_brush, dc_pen;
    int opaque, stretch;
    Point brush_origin;
    u32 palette;
    Point window_org, viewport_org, position;
    u32 align;
    Rect clip; // in device pixels
    int clipped, rop, fill_mode;
    ClipHole hole;
} SavedDC;
typedef struct {
    u32 handle, owner, surface, font, brush, pen, tid;
    u32 text, background, dc_brush, dc_pen;
    int opaque, painting, stretch, display;
    Point brush_origin;
    u32 palette;
    Point window_org, viewport_org, position;
    u32 align;
    Rect clip; // in device pixels
    ClipHole hole; // in the clip
    int clipped, rop, fill_mode;
    u32 *local_pixels;
    DibMirror *mirror; // of the selected bitmap section
    u32 bitmap, stock_pixel, lent;
    u32 width, height;
    unsigned depth;
    SavedDC saved[32];
} Context;
static Context contexts[32];
static u32 dc_serial, dc_lock;
// Only the thread that called GetDC releases the DC. Lock the shared slots
// during lookup and updates, never across a host request or a flush.
static void enter_dc(void) {
    while (__atomic_exchange_n(&dc_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave_dc(void) { __atomic_store_n(&dc_lock, 0, __ATOMIC_RELEASE); }
static u32 current_tid(void) { return DWORD(teb() + 0x24); }

// Any thread may draw through a window DC, as presentation threads do. The
// pixels are per thread. A memory DC stays with the thread that created it.
static Context *context(u32 dc) {
    Context *d = contexts + (dc & 31);
    enter_dc();
    int valid = dc && d->handle == dc &&
                (d->tid == current_tid() || (!d->bitmap && !d->local_pixels));
    leave_dc();
    if (!valid) {
        SetLastError(6);
        return NULL;
    }
    return d;
}
static u32 allocate_dc(u32 owner, u32 surface) {
    enter_dc();
    for (unsigned i = 0; i < 32; i++) {
        if (contexts[i].handle)
            continue;
        u32 handle = DC_BASE | ((++dc_serial & 0x7ffff) << 5) | i;
        contexts[i] = (Context){.handle = handle,
                                .tid = current_tid(),
                                .owner = owner,
                                .surface = surface,
                                .font = STOCK + 13,
                                .brush = STOCK,
                                .palette = STOCK + 15,
                                .pen = STOCK + 7,
                                .background = 0xffffff,
                                .dc_brush = 0xffffff,
                                .opaque = 2, .stretch = 1, .rop = 13, .fill_mode = 1};
        leave_dc();
        return handle;
    }
    leave_dc();
    SetLastError(8);
    return 0;
}
int wxe_own_window(u32);
// A valid window without pixels, such as a message-only or hidden helper,
// gets a metric DC. It selects fonts and reports capabilities.
static void check_canvas(u32 window);
u32 WIN(GetDC, 4) GetDC(u32 owner) {
    u32 surface = wxe_call(0x118, owner, 0, 0, 0);
    if (!surface && owner && wxe_own_window(owner)) surface = UINT32_MAX;
    if (!surface) {
        SetLastError(1400);
        return 0;
    }
    check_canvas(surface);
    u32 dc = allocate_dc(owner, surface);
    // A control that its parent draws now has only the picture in progress.
    Context *d = dc ? context(dc) : NULL;
    if (d) wxe_drawn_control(owner, &d->local_pixels, &d->width, &d->height);
    return dc;
}
static void discard_canvas(u32 window);
static int flush_window(u32 window);
// MM_TEXT uses one pixel per logical unit. Translate in wide arithmetic
// before applying the same bounds as the software raster operations.
static int device_point(const Context *d, int *x, int *y) {
    int64_t dx = (int64_t)*x - d->window_org.x + d->viewport_org.x;
    int64_t dy = (int64_t)*y - d->window_org.y + d->viewport_org.y;
    if (dx < -65536 || dx > 65536 || dy < -65536 || dy > 65536) return 0;
    *x = (int)dx;
    *y = (int)dy;
    return 1;
}

static Rect overlap(Rect a, Rect b) {
    return (Rect){max_i(a.left, b.left), max_i(a.top, b.top), min_i(a.right, b.right), min_i(a.bottom, b.bottom)};
}
// The part of a surface that a DC may change.
static Rect dc_bounds(const Context *d, int w, int h) {
    Rect r = {0, 0, w, h};
    return d->clipped ? overlap(r, d->clip) : r;
}

static int origin(u32 dc, int viewport, int set, int x, int y, Point *out) {
    Context *d = context(dc);
    if (!d || (!set && !out)) return 0;
    enter_dc();
    Point *p = viewport ? &d->viewport_org : &d->window_org;
    Point old = *p;
    if (set) *p = (Point){x, y};
    leave_dc();
    if (out) *out = old;
    return 1;
}
int WIN(SetWindowOrgEx, 16) SetWindowOrgEx(u32 dc, int x, int y, Point *old) {
    return origin(dc, 0, 1, x, y, old);
}
int WIN(SetViewportOrgEx, 16) SetViewportOrgEx(u32 dc, int x, int y, Point *old) {
    return origin(dc, 1, 1, x, y, old);
}
int WIN(GetWindowOrgEx, 8) GetWindowOrgEx(u32 dc, Point *out) {
    return origin(dc, 0, 0, 0, 0, out);
}
int WIN(GetViewportOrgEx, 8) GetViewportOrgEx(u32 dc, Point *out) {
    return origin(dc, 1, 0, 0, 0, out);
}
// MM_TEXT only moves the origin.
static int convert_points(u32 dc, Point *p, int n, int sign) {
    Point window, viewport;
    if (n < 0 || (n && !p) || !origin(dc, 0, 0, 0, 0, &window) || !origin(dc, 1, 0, 0, 0, &viewport)) return 0;
    for (; n; --n, ++p) {
        p->x += sign * (viewport.x - window.x);
        p->y += sign * (viewport.y - window.y);
    }
    return 1;
}
int WIN(LPtoDP, 12) LPtoDP(u32 dc, Point *p, int n) { return convert_points(dc, p, n, 1); }
int WIN(DPtoLP, 12) DPtoLP(u32 dc, Point *p, int n) { return convert_points(dc, p, n, -1); }
int WIN(GetMapMode, 4) GetMapMode(u32 dc) { return context(dc) ? 1 : 0; }
int WIN(SetMapMode, 8) SetMapMode(u32 dc, int mode) {
    if (mode != 1) { SetLastError(50); return 0; }
    return GetMapMode(dc);
}

#include "blit32.h"

// Owner drawing has local coordinates and independent clipping. Retain the
// parent surface ID for font measurement and GDI+ device capability queries.
u32 wxe_button_dc(u32 parent, u32 *pixels, u32 width, u32 height) {
    u32 dc = GetDC(parent);
    Context *d = context(dc);
    if (!d)
        return 0;
    d->local_pixels = pixels;
    d->width = width;
    d->height = height;
    return dc;
}
// The picture of a control ends. A DC that the program keeps draws on the
// window from now on.
void wxe_end_button(const u32 *pixels) {
    enter_dc();
    for (unsigned i = 0; i < 32; ++i)
        if (contexts[i].handle && contexts[i].local_pixels == pixels) contexts[i].local_pixels = NULL;
    leave_dc();
}
int WIN(ReleaseDC, 8) ReleaseDC(u32 owner, u32 handle) {
    Context *d = context(handle);
    if (!d || d->tid != current_tid() || d->bitmap || d->display || d->owner != owner || d->painting) {
        SetLastError(6);
        return 0;
    }
    int ok = d->local_pixels || flush_window(d->surface);
    enter_dc();
    *d = (Context){0};
    leave_dc();
    return ok;
}
int WIN(GetDeviceCaps, 8) GetDeviceCaps(u32 handle, int cap) {
    return context(handle) ? wxe_call(0x144, cap, 0, 0, 0) : 0;
}
// PE32 display surfaces are true colour.
u32 WIN(GetNearestColor, 8) GetNearestColor(u32 handle, u32 color) {
    return context(handle) ? color & 0xffffff : UINT32_MAX;
}
static Rect screen_rect(void) {
    return (Rect){0, 0, wxe_call(0x144, 8, 0, 0, 0), wxe_call(0x144, 10, 0, 0, 0)};
}
static u32 display_mode_cap(u32 cap, u32 value) { return wxe_call(0x144, cap, value, 0, 0); }
static int WxeGetDisplayCaps(int cap) { return wxe_call(0x144, cap, 0, 0, 0); }
static int display_frequency(void) {
    int hz = WxeGetDisplayCaps(116);
    return hz > 1 ? hz : 60;
}
// One logical adapter for all processes. Low LUID values are reserved.
static uint64_t wxe_display_luid(void) { return 0x577845; }
#include "../display_name.h"
#include "../monitor.h"
#include "../display_config.h"
typedef int(__stdcall *MonitorProc)(u32, u32, const Rect *, u32);
int WIN(EnumDisplayMonitors, 16) EnumDisplayMonitors(u32 dc, const Rect *clip, MonitorProc callback, u32 data) {
    if (!callback || (dc && !context(dc))) return 0;
    Rect r = screen_rect();
    if (clip) r = (Rect){max_i(r.left, clip->left), max_i(r.top, clip->top), min_i(r.right, clip->right),
                         min_i(r.bottom, clip->bottom)};
    return r.left >= r.right || r.top >= r.bottom || callback(1, dc, &r, data);
}
// Select a mode for this process. A field that is not given keeps its value.
static int change_mode(const DisplayModeW *mode, u32 flags) {
    enum { SUCCESS = 0, FAILED = -1, BAD_MODE = -2, BAD_FLAGS = -4, TEST = 2 };
    if (flags & ~0x5000001fu) return BAD_FLAGS;
    u32 wanted = 0;
    if (mode && mode->fields & 0x1c0000) {
        Rect r = screen_rect();
        u32 w = mode->fields & 0x80000 ? mode->width : (u32)r.right;
        u32 h = mode->fields & 0x100000 ? mode->height : (u32)r.bottom;
        if ((mode->fields & 0x40000) && mode->bits != 32) return BAD_MODE;
        if (!w || !h || w > 0xffff || h > 0xffff) return BAD_MODE;
        if ((mode->fields & 0x400000) && mode->frequency > 1 && mode->frequency != (u32)display_frequency())
            return BAD_MODE;
        wanted = w | h << 16;
        u32 offered = 0;
        for (u32 i = 0; offered != wanted; ++i)
            if (!(offered = display_mode_cap(CAP_MODE, i))) return BAD_MODE;
    }
    if (flags & TEST) return SUCCESS;
    return display_mode_cap(CAP_SET_MODE, wanted) ? SUCCESS : FAILED;
}
int WIN(ChangeDisplaySettingsExW, 20)
ChangeDisplaySettingsExW(const u16 *device, const DisplayModeW *mode, u32 window, u32 flags, void *data) {
    (void)device;
    (void)window;
    (void)data;
    return change_mode(mode, flags);
}
int WIN(ChangeDisplaySettingsW, 8) ChangeDisplaySettingsW(const DisplayModeW *mode, u32 flags) {
    return change_mode(mode, flags);
}
int WIN(ChangeDisplaySettingsA, 8) ChangeDisplaySettingsA(const DisplayModeA *mode, u32 flags) {
    DisplayModeW wide = {0};
    if (mode) {
        wide.fields = mode->fields;
        wide.width = mode->width;
        wide.height = mode->height;
        wide.bits = mode->bits;
        wide.frequency = mode->frequency;
    }
    return change_mode(mode ? &wide : NULL, flags);
}
#include "../display_settings.h"
u32 WIN(GdiEntry13, 0) GdiEntry13(void) { return display_uniqueness(screen_rect(), display_frequency()); }
// Clipping regions and class DCs do not exist here. The flags only narrow
// what a window DC may draw, so a plain client DC satisfies every request.
u32 WIN(GetDCEx, 12) GetDCEx(u32 window, u32 region, u32 flags) {
    (void)region;
    (void)flags;
    return GetDC(window);
}

// The window host draws the frame, the client area is all a program can paint.
u32 WIN(GetWindowDC, 4) GetWindowDC(u32 window) { return GetDC(window); }

int __stdcall GetWindowRect(u32 window, void *rect);
u32 WIN(MonitorFromWindow, 8) MonitorFromWindow(u32 window, u32 flags) {
    if (flags == 1 || flags == 2) return 1; // DEFAULTTOPRIMARY or DEFAULTTONEAREST
    if (flags > 2 || !window) return 0;
    if (window == 1) return 1; // desktop
    Rect r;
    if (!GetWindowRect(window, &r)) return 0;
    return MonitorFromRect(&r, flags);
}
u32 WIN(MonitorFromPoint, 12) MonitorFromPoint(Point pt, u32 flags) {
    if (flags == 1 || flags == 2) return 1;
    Rect r = screen_rect();
    return !flags && pt.x >= 0 && pt.y >= 0 && pt.x < r.right && pt.y < r.bottom;
}

u32 WIN(GetStockObject, 4) GetStockObject(unsigned i) { return i <= 19 && i != 9 ? STOCK + i : 0; }
static int stock_font(u32 h) { return h >= STOCK + 10 && h <= STOCK + 17 && h != STOCK + 15; }
enum { SYS_BRUSH = STOCK + 256, SYS_COLORS = 31 };
u32 WIN(GetSysColorBrush, 4) GetSysColorBrush(int index) {
    return (u32)index < SYS_COLORS ? SYS_BRUSH + index : 0;
}
static int stock_brush(u32 h) {
    return h - STOCK <= 5 || h == STOCK + 18 || h - SYS_BRUSH < SYS_COLORS;
}
static int in_use(u32 h) {
    for (unsigned i = 0; i < 32; ++i) {
        Context *d = contexts + i;
        for (unsigned j = 0; j < d->depth; j++) {
            SavedDC *s = &d->saved[j];
            if (s->font == h || s->brush == h || s->pen == h || s->palette == h)
                return 1;
        }
        if (d->handle && (d->font == h || d->brush == h || d->pen == h || d->palette == h))
            return 1;
    }
    return 0;
}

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
    static const LogicalFont fallback = {.attr = {.height = 16, .width = 8, .weight = 400},
                                         .face = L"System"};
    if (stock_font(h))
        return &fallback;
    unsigned i = h & 63;
    if ((h >> 24) != (FONT_BASE >> 24) || __atomic_load_n(font_ids + i, __ATOMIC_ACQUIRE) != h)
        return NULL;
    return &fonts[i];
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
typedef struct {
    u32 id, color, source, readers;
    Image tile;
    int mono;
} Brush;
static Brush brushes[128];
static u32 brush_counter;

// Brush slots and DC selections share the same lock.
static int brush(u32 h) {
    return (h >> 24) == (BRUSH_BASE >> 24) && brushes[h & 127].id == h;
}
static u32 create_brush(Brush value) {
    enter_dc();
    for (unsigned j = 0; j < 128; j++) {
        if (brushes[j].id) continue;
        value.id = BRUSH_BASE | ((++brush_counter & 0x1ffff) << 7) | j;
        brushes[j] = value;
        leave_dc();
        return value.id;
    }
    leave_dc();
    if (value.tile.bits) free(value.tile.bits);
    SetLastError(8);
    return 0;
}
u32 WIN(CreateSolidBrush, 4) CreateSolidBrush(u32 color) {
    return create_brush((Brush){.color = color});
}
u32 WIN(CreatePatternBrush, 4) CreatePatternBrush(u32 bitmap) {
    extern u32 *wxe_bitmap_snapshot(u32, int *, int *, int *);
    Brush value = {.source = bitmap};
    value.tile.bits = wxe_bitmap_snapshot(bitmap, &value.tile.w, &value.tile.h, &value.mono);
    return value.tile.bits ? create_brush(value) : 0;
}
u32 WIN(CreateBrushIndirect, 4) CreateBrushIndirect(const u32 *spec) {
    if (spec && spec[0] == 3) return CreatePatternBrush(spec[2]); // BS_PATTERN
    if (!spec || spec[0] != 0) { // BS_SOLID
        SetLastError(spec ? 50 : 87);
        return 0;
    }
    return CreateSolidBrush(spec[1]);
}
static int get_brush(u32 h, int size, u8 *out) {
    static const u32 shades[] = {0xffffff, 0xc0c0c0, 0x808080, 0x404040, 0, 0};
    u32 value[3] = {h == STOCK + 5, 0, 0};
    if (h - SYS_BRUSH < SYS_COLORS) {
        value[1] = GetSysColor(h - SYS_BRUSH);
    } else if (stock_brush(h)) {
        value[1] = h == STOCK + 18 ? 0xffffff : shades[h - STOCK];
    } else {
        enter_dc();
        if (!brush(h)) {
            leave_dc();
            SetLastError(6);
            return 0;
        }
        Brush *b = &brushes[h & 127];
        value[0] = b->source ? 3 : 0;
        value[1] = b->color;
        value[2] = b->source;
        leave_dc();
    }
    if (!out) return 12;
    if (size < 12) {
        SetLastError(122);
        return 0;
    }
    __builtin_memcpy(out, value, sizeof value);
    return 12;
}
// LOGPEN contains a style, a POINT width and a COLORREF on both ABIs.
typedef struct {
    int style, width, unused;
    u32 color;
} Pen;
_Static_assert(sizeof(Pen) == 16, "LOGPEN layout");
enum { PEN_BASE = 0x58000000 };
static struct {
    u32 id;
    Pen value;
} pens[128];
static u32 pen_serial;
static const Pen *pen_object(u32 h) {
    static const Pen white = {0, 1, 0, 0xffffff}, black = {0, 1, 0, 0}, empty = {5, 1, 0, 0};
    if (h == STOCK + 6)
        return &white;
    if (h == STOCK + 7 || h == STOCK + 19)
        return &black;
    if (h == STOCK + 8)
        return &empty;
    unsigned i = h & 127;
    return h && pens[i].id == h ? &pens[i].value : NULL;
}
u32 WIN(CreatePen, 12) CreatePen(int style, int width, u32 color) {
    if (style < 0 || style > 6 || width < 0 || width > 512) {
        SetLastError(87);
        return 0;
    }
    if (width > 1 && style >= 1 && style <= 4)
        style = 0;
    for (unsigned i = 0; i < 128; i++) {
        if (pens[i].id)
            continue;
        pens[i].value = (Pen){style, width, 0, color};
        return pens[i].id = PEN_BASE | ((++pen_serial & 0x1ffff) << 7) | i;
    }
    SetLastError(8);
    return 0;
}

static int get_object(u32 h, int size, u8 *out, int wide) {
    if (h == DEFAULT_BITMAP) {
        const u32 info[6] = {0, 1, 1, 4, 0x200001, 0};
        if (out && size < (int)sizeof info) { SetLastError(122); return 0; }
        if (out) __builtin_memcpy(out, info, sizeof info);
        return sizeof info;
    }
    if ((h >> 24) == 0x57) {
        extern int wxe_bitmap_info(u32, int, u8 *);
        return wxe_bitmap_info(h, size, out);
    }
    const Pen *pen = pen_object(h);
    if (pen) {
        if (!out)
            return sizeof(*pen);
        if (size < (int)sizeof(*pen)) {
            SetLastError(122);
            return 0;
        }
        __builtin_memcpy(out, pen, sizeof(*pen));
        return sizeof(*pen);
    }
    if (stock_brush(h) || (h >> 24) == (BRUSH_BASE >> 24))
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
        __builtin_memcpy(out + sizeof(font->attr), name, n - 1);
    }
    return bytes;
}
int WIN(GetObjectW, 12) GetObjectW(u32 h, int size, u8 *out) { return get_object(h, size, out, 1); }
int WIN(GetObjectA, 12) GetObjectA(u32 h, int size, u8 *out) { return get_object(h, size, out, 0); }
#include "regions.h"
// Extents have no effect in MM_TEXT, the only mapping mode.
static int extent(u32 dc, Point *old) {
    if (!context(dc)) return 0;
    if (old) *old = (Point){1, 1};
    return 1;
}
int WIN(SetWindowExtEx, 16) SetWindowExtEx(u32 dc, int x, int y, Point *old) { return (void)x, (void)y, extent(dc, old); }
int WIN(SetViewportExtEx, 16) SetViewportExtEx(u32 dc, int x, int y, Point *old) { return (void)x, (void)y, extent(dc, old); }
int WIN(ScaleWindowExtEx, 24) ScaleWindowExtEx(u32 dc, int xn, int xd, int yn, int yd, Point *old) {
    return (void)xn, (void)yn, xd && yd ? extent(dc, old) : 0;
}
int WIN(ScaleViewportExtEx, 24) ScaleViewportExtEx(u32 dc, int xn, int xd, int yn, int yd, Point *old) {
    return (void)xn, (void)yn, xd && yd ? extent(dc, old) : 0;
}
int WIN(OffsetViewportOrgEx, 16) OffsetViewportOrgEx(u32 dc, int x, int y, Point *old) {
    Point at;
    return GetViewportOrgEx(dc, &at) && SetViewportOrgEx(dc, at.x + x, at.y + y, old);
}
int WIN(OffsetWindowOrgEx, 16) OffsetWindowOrgEx(u32 dc, int x, int y, Point *old) {
    Point at;
    return GetWindowOrgEx(dc, &at) && SetWindowOrgEx(dc, at.x + x, at.y + y, old);
}
// Driver escapes belong to printers. Zero says that none is implemented.
int WIN(Escape, 20) Escape(u32 dc, int escape, int size, const char *in, void *out) {
    return (void)dc, (void)escape, (void)size, (void)in, (void)out, 0;
}
int WIN(UnrealizeObject, 4) UnrealizeObject(u32 object) { return object != 0; }
// Windows metafiles are not supported, so no handle can exist.
u32 WIN(SetMetaFileBitsEx, 8) SetMetaFileBitsEx(u32 size, const void *data) {
    SetLastError(size && data ? 50 : 87);
    return 0;
}
int WIN(PlayMetaFile, 8) PlayMetaFile(u32 dc, u32 file) { return (void)dc, (void)file, SetLastError(6), 0; }
int WIN(DeleteMetaFile, 4) DeleteMetaFile(u32 file) { return (void)file, SetLastError(6), 0; }
typedef struct {
    u32 id, count;
    u32 colors[256];
} Palette;
static Palette palettes[64];
static u32 palette_serial;
static Palette default_palette = {STOCK + 15, 20, {
    0, 0x000080, 0x008000, 0x008080, 0x800000, 0x800080, 0x808000,
    0xc0c0c0, 0xc0dcc0, 0xf0caa6, 0xf0fbff, 0xa4a0a0, 0x808080,
    0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00, 0xffffff}};

// Caller holds dc_lock.
static Palette *lookup_palette(u32 h) {
    if (h == STOCK + 15) return &default_palette;
    Palette *p = &palettes[h & 63];
    return h && p->id == h ? p : NULL;
}

u32 WIN(CreatePalette, 4) CreatePalette(const u16 *spec) {
    if (!spec || spec[0] != 0x300) return 0;
    u32 count = spec[1];
    if (!count || count > 256) return 0;
    enter_dc();
    for (unsigned i = 0; i < 64; ++i) {
        Palette *p = &palettes[i];
        if (p->id) continue;
        u32 id = 0x59000000 | ((++palette_serial & 0x3ffff) << 6) | i;
        p->id = id;
        p->count = count;
        __builtin_memcpy(p->colors, spec + 2, count * 4);
        leave_dc();
        return id;
    }
    leave_dc();
    return 0;
}

// The system colours, a cube of 6 x 6 x 6 colours and greys.
u32 WIN(CreateHalftonePalette, 4) CreateHalftonePalette(u32 dc) {
    if (dc && !context(dc)) return 0;
    u32 spec[257] = {0x300 | 256u << 16}, n = 1;
    for (u32 i = 0; i < 20; ++i) spec[n++] = default_palette.colors[i];
    for (u32 i = 0; i < 216; ++i) spec[n++] = i / 36 * 51 << 16 | i / 6 % 6 * 51 << 8 | i % 6 * 51;
    for (u32 i = 1; n < 257; ++i) spec[n++] = i * 12 * 0x010101;
    return CreatePalette((const u16 *)spec);
}
// Only sections with up to 8 bits have a table.
static u32 section_colors(u32 dc, u32 first, u32 count, u32 *out, const u32 *in) {
    if (!context(dc) || (!out && !in)) {
        SetLastError(87);
        return 0;
    }
    enter_dc();
    u32 n = wxe_dib_colors(contexts[dc & 31].mirror, first, count, out, in);
    leave_dc();
    return n;
}
u32 WIN(GetDIBColorTable, 16) GetDIBColorTable(u32 dc, u32 first, u32 count, u32 *out) {
    return section_colors(dc, first, count, out, NULL);
}
u32 WIN(SetDIBColorTable, 16) SetDIBColorTable(u32 dc, u32 first, u32 count, const u32 *in) {
    return section_colors(dc, first, count, NULL, in);
}

u32 WIN(GetPaletteEntries, 16) GetPaletteEntries(u32 h, u32 start, u32 count, void *entries) {
    enter_dc();
    Palette *p = lookup_palette(h);
    u32 n = 0;
    if (p && !entries) n = p->count;
    else if (p && start < p->count) {
        n = count < p->count - start ? count : p->count - start;
        __builtin_memcpy(entries, p->colors + start, n * 4);
    }
    leave_dc();
    return n;
}

u32 WIN(SetPaletteEntries, 16) SetPaletteEntries(u32 h, u32 start, u32 count, const u32 *entries) {
    enter_dc();
    Palette *p = h == STOCK + 15 ? NULL : lookup_palette(h);
    u32 n = 0;
    if (p && entries && start < p->count) {
        n = count < p->count - start ? count : p->count - start;
        __builtin_memcpy(p->colors + start, entries, n * 4);
    }
    leave_dc();
    return n;
}
int WIN(ResizePalette, 8) ResizePalette(u32 h, u32 count) {
    enter_dc();
    Palette *p = h == STOCK + 15 ? NULL : lookup_palette(h);
    int ok = p && count && count <= 256;
    if (ok) {
        for (u32 i = p->count; i < count; ++i) p->colors[i] = 0;
        p->count = count;
    }
    leave_dc();
    if (!ok) SetLastError(87);
    return ok;
}
u32 WIN(GetNearestPaletteIndex, 8) GetNearestPaletteIndex(u32 h, u32 color) {
    u32 entries[256], n = GetPaletteEntries(h, 0, 256, entries), best = UINT32_MAX, index = UINT32_MAX;
    for (u32 i = 0; i < n && best; ++i) {
        u32 sum = 0;
        for (int shift = 0; shift < 24; shift += 8) {
            int d = (int)(entries[i] >> shift & 255) - (int)(color >> shift & 255);
            sum += (u32)(d * d);
        }
        if (sum < best) best = sum, index = i;
    }
    return index; // CLR_INVALID without a palette
}

u32 WIN(SelectPalette, 12) SelectPalette(u32 dc, u32 h, int background) {
    (void)background;
    Context *d = context(dc);
    if (!d) return 0;
    enter_dc();
    u32 old = 0;
    if (lookup_palette(h)) {
        old = d->palette;
        d->palette = h;
    }
    leave_dc();
    return old;
}

u32 WIN(RealizePalette, 4) RealizePalette(u32 dc) {
    return context(dc) ? 0 : UINT32_MAX;
}

static int delete_object(u32 h, u32 **tile) {
    Region *region = lookup_region(h);
    if (region) {
        set_region(region, (Rect){0}, NULL, 0);
        region->id = 0;
        return 1;
    }
    if (h - STOCK < 20 || h - SYS_BRUSH < SYS_COLORS || in_use(h))
        return 0;
    Palette *palette = lookup_palette(h);
    if (palette) {
        palette->id = 0;
        return 1;
    }
    if (pen_object(h)) {
        pens[h & 127].id = 0;
        return 1;
    }
    if ((h >> 24) == (BRUSH_BASE >> 24)) {
        if (!brush(h)) {
            SetLastError(6);
            return 0;
        }
        Brush *b = &brushes[h & 127];
        if (b->readers) return 0;
        *tile = b->tile.bits;
        *b = (Brush){0};
        return 1;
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
int WIN(DeleteObject, 4) DeleteObject(u32 h) {
    if ((h >> 24) == 0x57) {
        extern int wxe_delete_bitmap(u32);
        return wxe_delete_bitmap(h);
    }
    u32 *tile = NULL;
    enter_dc();
    int ok = delete_object(h, &tile);
    leave_dc();
    if (tile) free(tile);
    return ok;
}
u32 wxe_font_message(u32 hwnd, u32 msg, u32 h) {
    if (!hwnd)
        return 0;
    if (msg != 0x31) {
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
        if (!wxe_call(0x149, hwnd, height, 0, 0))
            return 0;
    }
    enter_dc();
    unsigned slot = 128;
    u32 result = 0;
    for (unsigned i = 0; i < 128; i++) {
        if (selected[i].hwnd == hwnd) {
            slot = i;
            break;
        }
        if (!selected[i].hwnd && slot == 128)
            slot = i;
    }
    if (slot < 128) {
        if (msg == 0x31)
            result = selected[slot].font;
        else {
            selected[slot].hwnd = h ? hwnd : 0;
            selected[slot].font = h;
        }
    }
    leave_dc();
    return result;
}
// One retained, top-down ARGB client area per WXE window, shared between
// ordinary GDI and GDI+. Only the checked DIB service sees the final frame.
typedef struct Canvas {
    struct Canvas *next;
    u32 window, width, height, *pixels;
    int dirty;
    int check; // the window may have another size by now
} Canvas;
// Per-thread retained surfaces. Only the head lives in the TEB, after
// the exit flag (0x814) and before the TLS generations (0x900).
#define canvas_head (*(Canvas **)PTR(teb() + 0x818))
static Canvas *find_canvas(u32 window) {
    for (Canvas *c = canvas_head; c; c = c->next)
        if (c->window == window) return c;
    return NULL;
}
static void discard_canvas(u32 window) {
    Canvas **link = &canvas_head;
    while (*link) {
        Canvas *c = *link;
        if (!window || c->window == window) {
            *link = c->next;
            free(c);
        } else {
            link = &c->next;
        }
    }
}
static int client_size(u32 window, u32 *w, u32 *h) {
    u32 rect[4];
    if (!wxe_call(0x11d, window, U(rect), 0, 0)) return 0;
    *w = rect[2];
    *h = rect[3];
    return *w && *h && *w <= 8192 && *h <= 8192 && *w * *h <= 16777216;
}
static void check_canvas(u32 window) {
    Canvas *c = find_canvas(window);
    if (c) c->check = 1;
}
void wxe_dc_resized(u32 window) {
    Canvas *c = find_canvas(window);
    u32 w = 0, h = 0;
    if (!c || (client_size(window, &w, &h) && c->width == w && c->height == h)) return;
    c->check = 1;
    c->dirty = 0; // the window no longer takes a picture of the old size
}
u32 wxe_class_background(u32 window);
enum { BLACKNESS = 0x42, WHITENESS = 0xff0062, DSTINVERT = 0x550009,
       PATCOPY = 0xf00021, PATINVERT = 0x5a0049 };
// GDI writes 0 into the alpha of memory that a program lends (dc_memory.c).
// Its own bitmaps and windows are opaque.
static u32 opaque_color(const Context *d, u32 value) { return (d->lent ? 0 : 0xff000000) | swap_rb(value); }

// Reduce the signed origin before subtraction, including INT_MIN.
static int tile_start(int pos, int origin, int extent) {
    return (pos + extent - origin % extent) % extent;
}
static int brush_rect(Context *d, Image *im, Rect area, u32 handle, u32 op) {
    int l = max_i(0, area.left), t = max_i(0, area.top);
    int r = min_i(im->w, area.right), b = min_i(im->h, area.bottom);
    if (l >= r || t >= b) return 1;
    Brush *pattern = NULL;
    u32 color = opaque_color(d, op == BLACKNESS ? 0 : 0xffffff);
    if (op == PATCOPY || op == PATINVERT) {
        if (handle && handle <= 31) {
            color = opaque_color(d, GetSysColor(handle - 1));
        } else if (stock_brush(handle)) {
            u32 value[3];
            if (!get_brush(handle, sizeof value, (u8 *)value)) return 0;
            if (value[0] == 1) return 1; // NULL_BRUSH
            color = opaque_color(d, handle == STOCK + 18 ? d->dc_brush : value[1]);
        } else {
            // FillRect can use an unselected brush. Pin the tile across
            // rendering without holding the DC lock in a pixel loop.
            enter_dc();
            if (!brush(handle)) {
                leave_dc();
                SetLastError(6);
                return 0;
            }
            Brush *slot = &brushes[handle & 127];
            if (slot->tile.bits) {
                ++slot->readers;
                pattern = slot;
            } else {
                color = opaque_color(d, slot->color);
            }
            leave_dc();
        }
    }
    int invert = op == DSTINVERT || op == PATINVERT;
    if (!pattern && !invert) {
        fill(im, l, t, r, b, color);
        return 1;
    }
    int start = pattern ? tile_start(l, d->brush_origin.x, pattern->tile.w) : 0;
    int v = pattern ? tile_start(t, d->brush_origin.y, pattern->tile.h) : 0;
    u32 text = opaque_color(d, d->text), background = opaque_color(d, d->background);
    for (int y = t; y < b; ++y) {
        u32 *dst = row(im, y);
        const u32 *src = pattern ? row(&pattern->tile, v) : NULL;
        int u = start;
        for (int x = l; x < r; ++x) {
            if (src) {
                color = src[u];
                if (pattern->mono) color = color & 0xffffff ? background : text;
                if (++u == pattern->tile.w) u = 0;
            }
            dst[x] = invert ? dst[x] ^ (color & 0xffffff) : color;
        }
        if (pattern && ++v == pattern->tile.h) v = 0;
    }
    if (pattern) {
        enter_dc();
        --pattern->readers;
        leave_dc();
    }
    return 1;
}
u32 *wxe_dc_pixels(u32 handle, int *width, int *height) {
    Context *d = context(handle);
    if (!d || (!d->local_pixels && d->surface == UINT32_MAX))
        return NULL;
    if (d->local_pixels) {
        wxe_dib_load(d->mirror);
        *width = d->width;
        *height = d->height;
        return d->local_pixels;
    }
    Canvas *c = find_canvas(d->surface), *old = NULL;
    u32 w, h;
    if (c && c->check) {
        c->check = 0;
        // A minimized window keeps its pixels.
        if (client_size(d->surface, &w, &h) && (w != c->width || h != c->height)) {
            old = c;
            c = NULL;
        }
    }
    if (!c) {
        if (!old && !client_size(d->surface, &w, &h))
            return NULL;
        c = malloc(sizeof *c + 4 * w * h);
        if (!c) {
            SetLastError(8);
            return NULL;
        }
        u32 *pixels = (u32 *)(c + 1);
        // Never publish uninitialized PE heap memory to the window host.
        Image im = {pixels, (int)w, (int)h, 0};
        u32 background = wxe_class_background(d->surface);
        if (!background || background == STOCK + 5 ||
            !brush_rect(d, &im, image_bounds(&im), background, PATCOPY))
            fill(&im, 0, 0, w, h, opaque_color(d, d->background));
        c->dirty = 0;
        c->check = 0;
        if (old) {
            // Both sizes have this part in common.
            u32 columns = w < old->width ? w : old->width;
            for (u32 y = 0; y < h && y < old->height; ++y)
                __builtin_memcpy(pixels + y * w, old->pixels + y * old->width, columns * 4);
            c->dirty = old->dirty;
            discard_canvas(d->surface);
        }
        c->next = canvas_head;
        c->pixels = pixels;
        c->width = w;
        c->height = h;
        c->window = d->surface;
        canvas_head = c;
    }
    if (d->surface != c->window)
        return NULL;
    *width = c->width;
    *height = c->height;
    return c->pixels;
}
// A renderer reads the bitmap of a memory DC that another thread created.
const u32 *wxe_source_pixels(u32 handle, int *width, int *height) {
    Context *d = contexts + (handle & 31);
    const u32 *pixels = NULL;
    enter_dc();
    if (handle && d->handle == handle && d->local_pixels) {
        wxe_dib_load(d->mirror);
        *width = d->width;
        *height = d->height;
        pixels = d->local_pixels;
    }
    leave_dc();
    return pixels ? pixels : wxe_dc_pixels(handle, width, height);
}
int wxe_dc_valid(u32 handle, const u32 *bits, u32 width, u32 height) {
    Context *d = context(handle);
    if (d && d->local_pixels)
        return bits == d->local_pixels && width == d->width && height == d->height;
    Canvas *c = d ? find_canvas(d->surface) : NULL;
    return c && bits && bits == c->pixels && c->window == d->surface &&
           width == c->width && height == c->height;
}
void wxe_dc_dirty(u32 dc) {
    Context *d = context(dc);
    if (d && d->local_pixels) wxe_dib_store(d->mirror);
    Canvas *c = d && !d->local_pixels ? find_canvas(d->surface) : NULL;
    if (c) c->dirty = 1;
}
// GDI+ draws on the pixels later, until wxe_dc_end or the next GDI call.
void wxe_dc_begin(u32 dc) {
    int w, h;
    if (!wxe_dc_pixels(dc, &w, &h)) return;
    wxe_dc_dirty(dc);
    DibMirror *mirror = contexts[dc & 31].mirror;
    if (mirror) mirror->drawing = 1;
}
void wxe_dc_end(u32 dc) {
    Context *d = context(dc);
    if (d && d->mirror && d->mirror->drawing) wxe_dib_store(d->mirror);
}
static int send_frame(u32 window, u32 w, u32 h, const u32 *pixels) {
    u32 info[10] = {40, w, 0u - h, 0x00200001};
    if (window >= 0x40000000) return wxe_call(0x160, window, w, h, U(pixels)) != 0;
    return wxe_call12(0x115, window, 0, 0, w, h, 0, 0, 0, h, U(pixels), U(info), 0) == h;
}
static int flush_canvas(Canvas *c) {
    if (!c->dirty)
        return 1;
    if (!send_frame(c->window, c->width, c->height, c->pixels)) return 0;
    c->dirty = 0;
    return 1;
}

static int flush_window(u32 window) {
    Canvas *c = find_canvas(window);
    return !c || flush_canvas(c);
}
// Present the same pixels again after the window changed its look.
void wxe_repaint_layer(u32 window) {
    Canvas *c = find_canvas(window);
    if (!c) return;
    c->dirty = 1;
    flush_canvas(c);
}
int WIN(GdiFlush, 0) GdiFlush(void) {
    int ok = 1;
    for (Canvas *c = canvas_head; c; c = c->next)
        ok &= flush_canvas(c);
    return ok;
}

typedef struct {
    u32 dc, erase;
    int rect[4];
    u32 restore, update;
    u8 reserved[32];
} Paint;
_Static_assert(sizeof(Paint) == 64, "PE32 PAINTSTRUCT");
#include "erase32.h"
u32 WIN(BeginPaint, 8) BeginPaint(u32 window, Paint *ps) {
    if (!window || !ps) {
        SetLastError(87);
        return 0;
    }
    Paint p = {0};
    if (!wxe_call(0x11d, window, U(p.rect), 0, 0) || !(p.dc = GetDC(window)))
        return 0;
    context(p.dc)->painting = 1;
    *ps = p;
    ps->erase = send_erase(window, p.dc, (Rect){p.rect[0], p.rect[1], p.rect[2], p.rect[3]});
    return p.dc;
}
int WIN(EndPaint, 8) EndPaint(u32 window, const Paint *ps) {
    Context *d = ps ? context(ps->dc) : NULL;
    if (!d || d->tid != current_tid() || !d->painting || d->owner != window) {
        SetLastError(6);
        return 0;
    }
    d->painting = 0;
    return ReleaseDC(window, ps->dc);
}

void wxe_release_window_dc(u32 hwnd) {
    discard_canvas(hwnd);
    forget_erased(hwnd);
    enter_dc();
    for (unsigned i = 0; i < 128; i++)
        if (selected[i].hwnd == hwnd)
            selected[i].hwnd = selected[i].font = 0;
    for (unsigned i = 0; i < 32; i++)
        if (contexts[i].tid == current_tid() && !contexts[i].bitmap && contexts[i].surface == hwnd)
            contexts[i] = (Context){0};
    leave_dc();
}

u32 WIN(SelectObject, 8) SelectObject(u32 handle, u32 h) {
    Context *d = context(handle);
    if (!d)
        return 0;
    if (h == DEFAULT_BITMAP || (h >> 24) == 0x57)
        return select_bitmap(d, h);
    enter_dc();
    u32 *slot;
    if (font_object(h))
        slot = &d->font;
    else if (stock_brush(h) || brush(h))
        slot = &d->brush;
    else if (pen_object(h))
        slot = &d->pen;
    else {
        leave_dc();
        SetLastError(6);
        return 0;
    }
    u32 old = *slot;
    *slot = h;
    leave_dc();
    return old;
}
u32 WIN(GetCurrentObject, 8) GetCurrentObject(u32 handle, u32 type) {
    Context *d = context(handle);
    if (!d)
        return 0;
    return type == 1 ? d->pen : type == 2 ? d->brush : type == 5 ? d->palette : type == 6 ? d->font : type == 7 ? d->bitmap : 0;
}

static u32 change_color(u32 *slot, u32 color) {
    u32 old = *slot;
    *slot = color;
    return old;
}
u32 WIN(SetTextColor, 8) SetTextColor(u32 dc, u32 color) {
    Context *d = context(dc);
    return d ? change_color(&d->text, color) : UINT32_MAX;
}
u32 WIN(SetBkColor, 8) SetBkColor(u32 dc, u32 color) {
    Context *d = context(dc);
    if (!d) return UINT32_MAX;
    // A cross-thread color-to-mono BitBlt reads the source background.
    enter_dc();
    u32 old = change_color(&d->background, color);
    leave_dc();
    return old;
}
u32 WIN(SetDCBrushColor, 8) SetDCBrushColor(u32 dc, u32 color) {
    Context *d = context(dc);
    return d ? change_color(&d->dc_brush, color) : UINT32_MAX;
}
u32 WIN(SetDCPenColor, 8) SetDCPenColor(u32 dc, u32 color) {
    Context *d = context(dc);
    return d ? change_color(&d->dc_pen, color) : UINT32_MAX;
}
int WIN(SetBkMode, 8) SetBkMode(u32 dc, int mode) {
    Context *d = context(dc);
    if (!d || (mode != 1 && mode != 2))
        return 0;
    int previous = d->opaque;
    d->opaque = mode;
    return previous;
}

// The same 8x16 anyOS monospace fallback used by the Win64 GDI renderer.
// Logical sizes scale the cell. Keep measurement independent of any window.
typedef struct {
    int height, ascent, descent, internal, external, average, maximum, weight, overhang, aspect_x, aspect_y;
    u16 first, last, fallback, space;
    u8 italic, underlined, struck, family, charset, pad[3];
} TextMetrics;
_Static_assert(sizeof(TextMetrics) == 60, "TEXTMETRICW layout");
#include "../fixed_font.h"
static int fixed_object(u32 font) {
    const LogicalFont *f = font_object(font);
    return f && (font == STOCK + 10 || font == STOCK + 11 || font == STOCK + 16 || fixed_font(f->face, f->attr.pitch));
}
static u32 face_flag(const Context *d) { return fixed_object(d->font) ? TEXT_FIXED : 0; }
static int metrics(u32 dc, TextMetrics *m) {
    Context *d = context(dc);
    if (!d)
        return 0;
    const LogicalFont *f = font_object(d->font);
    if (!f)
        return 0;
    FontAttributes a = f->attr;
    if (a.height < -256 || a.height > 256 || a.width < 0 || a.width > 256) {
        SetLastError(50);
        return 0;
    }
    int h = a.height < 0 ? -a.height : a.height ? a.height : 16;
    int w = a.width ? a.width : (h + 1) / 2;
    int descent = (h * 3 + 8) / 16;
    *m = (TextMetrics){.height = h,
                       .ascent = h - descent,
                       .descent = descent,
                       .average = w,
                       .maximum = w,
                       .weight = a.weight ? a.weight : 400,
                       .aspect_x = 1,
                       .aspect_y = 1,
                       .first = ' ',
                       .last = '~',
                       .fallback = '?',
                       .space = ' ',
                       .italic = a.italic,
                       .underlined = a.underline,
                       .struck = a.strikeout,
                       .family = 0x27, // FF_SWISS, TrueType, vector, variable widths
                       .charset = a.charset};
    if (fixed_object(d->font)) {
        const FixedFont x = fixed_metrics(a.height);
        m->ascent = x.ascent, m->descent = x.descent, m->height = x.ascent + x.descent;
        m->internal = m->height - x.size; // text is drawn in the size of the characters
        m->average = m->maximum = x.width;
        m->family = 0x36; // FF_MODERN, and no TMPF_FIXED_PITCH, which means the opposite
    }
    return 1;
}
int WIN(GetTextMetricsW, 8) GetTextMetricsW(u32 dc, TextMetrics *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    return metrics(dc, out);
}
#include "../textmetrics.h"
int WIN(GetBrushOrgEx, 8) GetBrushOrgEx(u32 dc, Point *out) {
    Context *d = context(dc);
    if (!d || !out) return 0;
    *out = d->brush_origin;
    return 1;
}
int WIN(SetBrushOrgEx, 16) SetBrushOrgEx(u32 dc, int x, int y, Point *out) {
    Context *d = context(dc);
    if (!d) return 0;
    if (out) *out = d->brush_origin;
    d->brush_origin = (Point){x, y};
    return 1;
}

static int paint_part(Context *d, Rect area, u32 handle, u32 op) {
    if (!device_point(d, &area.left, &area.top) || !device_point(d, &area.right, &area.bottom)) return 0;
    if ((op == PATCOPY || op == PATINVERT) && handle == STOCK + 5) return 1;
    int w, h;
    u32 *pixels = wxe_dc_pixels(d->handle, &w, &h);
    if (!pixels) return 0;
    Image im = {pixels, w, h, 0};
    if (!brush_rect(d, &im, overlap(area, dc_bounds(d, w, h)), handle, op)) return 0;
    wxe_dc_dirty(d->handle);
    return 1;
}
static int paint_rect(Context *d, Rect area, u32 handle, u32 op) {
    ClipWalk walk = {0};
    int ok = 0;
    while (d && clip_next(&d->hole, &d->clip, &d->clipped, &walk)) ok |= paint_part(d, area, handle, op);
    return ok;
}
int WIN(FillRect, 12) FillRect(u32 dc, const Rect *rect, u32 handle) {
    Context *d = context(dc);
    return d && rect && paint_rect(d, *rect, handle, PATCOPY);
}
int WIN(PatBlt, 24) PatBlt(u32 dc, int x, int y, int w, int h, u32 op) {
    Context *d = context(dc);
    if (!d) return 0;
    if (op != PATCOPY && op != PATINVERT && op != DSTINVERT &&
        op != BLACKNESS && op != WHITENESS) {
        SetLastError(50);
        return 0;
    }
    if (w <= 0 || h <= 0 || !limited(x) || !limited(y) || !limited(w) || !limited(h)) {
        SetLastError(87);
        return 0;
    }
    return paint_rect(d, (Rect){x, y, x + w, y + h}, d->brush, op);
}

static int rectangle_part(u32 dc, int l, int t, int r, int b) {
    Context *d = context(dc);
    if (!d || l >= r || t >= b || !limited(l) || !limited(t) || !limited(r) || !limited(b))
        return 0;
    if (!device_point(d, &l, &t) || !device_point(d, &r, &b)) return 0;
    const Pen *p = pen_object(d->pen);
    if (!p) return 0;
    int w, h;
    u32 *pixels = wxe_dc_pixels(dc, &w, &h);
    if (!pixels)
        return 0;
    Image im = {pixels, w, h, 0};
    u32 outline = opaque_color(d, d->pen == STOCK + 19 ? d->dc_pen : p->color);
    int width = max_i(p->width, 1);
    if (p->style == 5) {
        --r;
        --b;
    }
    int inset = p->style == 6 ? width : 0;
    Rect interior = {l + inset, t + inset, r - inset, b - inset};
    Rect clip = dc_bounds(d, w, h);
    if (!brush_rect(d, &im, overlap(interior, clip), d->brush, PATCOPY)) return 0;
    if (p->style == 6) {
        // PS_INSIDEFRAME keeps even a wide stroke inside the given bounds.
        fill_clipped(&im, clip, l, t, r, min_i(t + width, b), outline);
        fill_clipped(&im, clip, l, max_i(b - width, t), r, b, outline);
        fill_clipped(&im, clip, l, t + width, min_i(l + width, r), b - width, outline);
        fill_clipped(&im, clip, max_i(r - width, l), t + width, r, b - width, outline);
    } else if (p->style != 5) {
        if (p->style && d->opaque == 2)
            raster_rectangle(&im, clip, l, t, r, b, 0, 0, 0, 1, opaque_color(d, d->background), 13);
        raster_rectangle(&im, clip, l, t, r, b, 0, 0, p->style, width, outline, d->rop);
    }
    wxe_dc_dirty(dc);
    return 1;
}
int WIN(Rectangle, 20) Rectangle(u32 dc, int l, int t, int r, int b) {
    Context *d = context(dc);
    ClipWalk walk = {0};
    int ok = 0;
    while (d && clip_next(&d->hole, &d->clip, &d->clipped, &walk)) ok |= rectangle_part(dc, l, t, r, b);
    return ok;
}

int WIN(LineTo, 12) LineTo(u32 dc, int x, int y) {
    Context *d = context(dc);
    if (!d) return 0;
    Point start = d->position, end = {x, y};
    if (!limited(start.x) || !limited(start.y) || !limited(x) || !limited(y) ||
        !device_point(d, &start.x, &start.y) || !device_point(d, &end.x, &end.y) ||
        !limited(start.x) || !limited(start.y) || !limited(end.x) || !limited(end.y)) return 0;
    const Pen *p = pen_object(d->pen);
    int w, h;
    u32 *pixels = p ? wxe_dc_pixels(dc, &w, &h) : NULL;
    if (!pixels) return 0;
    Image im = {pixels, w, h, 0};
    // A one pixel line of an inside frame pen is an ordinary solid line.
    raster_stroke(&im, dc_bounds(d, w, h), start, end, p->style == 6 ? 0 : p->style, max_i(p->width, 1),
                  opaque_color(d, d->pen == STOCK + 19 ? d->dc_pen : p->color), d->rop);
    d->position = (Point){x, y};
    wxe_dc_dirty(dc);
    return 1;
}
// Alternate pixels are inverted, so a second call removes the rectangle.
int WIN(DrawFocusRect, 8) DrawFocusRect(u32 dc, const Rect *r) {
    Context *d = context(dc);
    if (!d || !r) return 0;
    Rect box = *r;
    if (!device_point(d, &box.left, &box.top) || !device_point(d, &box.right, &box.bottom)) return 0;
    int w, h;
    u32 *pixels = wxe_dc_pixels(dc, &w, &h);
    if (!pixels) return 0;
    Image im = {pixels, w, h, 0};
    Rect clip = overlap(box, dc_bounds(d, w, h));
    for (int y = clip.top; y < clip.bottom; ++y) {
        u32 *line = row(&im, y);
        int edge = y == box.top || y == box.bottom - 1;
        for (int x = clip.left; x < clip.right; ++x)
            if ((edge || x == box.left || x == box.right - 1) && !((x + y) & 1)) line[x] ^= 0xffffff;
    }
    wxe_dc_dirty(dc);
    return 1;
}

// The font host belongs to a thread's top-level window. A child window and a
// metric DC have none and use the one of the calling thread. Without any
// window the letters come from their outlines.
extern int wxe_text_cached(uintptr_t surface, const u16 *, int, void *, int *hit);
int __stdcall wxe_large_text(const u16 *, int, void *); // gdi_large_text.h
int wxe_text_host(uintptr_t surface, const u16 *s, int n, void *request) {
    return (surface && wxe_call(0x152, surface, U(s), n, U(request))) || wxe_large_text(s, n, request);
}
static int request_text(u32 surface, const u16 *s, int n, void *request) {
    int hit;
    if (!surface || surface >= 0x40000000) surface = wxe_call(0x118, 0, 0, 0, 0);
    if (surface == UINT32_MAX) surface = 0;
    return wxe_text_cached(surface, s, n, request, &hit);
}
#include "../gdi_text.h"
static int no_text_host(void) {
    u32 surface = wxe_call(0x118, 0, 0, 0, 0);
    return !surface || surface == UINT32_MAX;
}
#include "font.h"
#include "../text_fallback.h"

int WIN(GetTextExtentPoint32W, 16) GetTextExtentPoint32W(u32 dc, const u16 *s, int n, int *out) {
    if (!s || !out || n < 0 || n > 65535) {
        SetLastError(87);
        return 0;
    }
    TextMetrics m;
    if (!metrics(dc, &m))
        return 0;
    // Use the calling thread's font host for display and control DCs alike.
    if (n > 0 && n <= 4096) {
        Rect line = {0};
        // DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX. Ampersands are
        // literal and the caller's string need not be NUL-terminated.
        if (draw_wide(0, s, n, &line, 0xc20 | face_flag(context(dc)), m.height - m.internal, NULL, 0, 0, 0,
                      0, 0, 0, (Rect){0})) {
            out[0] = line.right;
            out[1] = line.bottom;
            return 1;
        }
        if (!no_text_host()) return 0;
    }
    out[0] = n * m.average;
    out[1] = m.height;
    return 1;
}

int WIN(GetTextExtentPoint32A, 16) GetTextExtentPoint32A(u32 dc, const char *s, int n, int *out) {
    if (!s || !out || n < 0 || n > 65535) {
        SetLastError(87);
        return 0;
    }
    if (!n) return GetTextExtentPoint32W(dc, (const u16 *)s, 0, out);
    u16 *wide = malloc(n * sizeof(u16));
    if (!wide) {
        SetLastError(8);
        return 0;
    }
    int units = MultiByteToWideChar(0, 0, s, n, wide, n);
    int ok = units > 0 && GetTextExtentPoint32W(dc, wide, units, out);
    free(wide);
    return ok;
}

int __stdcall DrawTextW(u32, const u16 *, int, Rect *, u32);
#include "../gdi_ellipsis.h"
int WIN(DrawTextW, 20) DrawTextW(u32 dc, const u16 *s, int n, Rect *r, u32 flags) {
    Context *d = context(dc);
    TextMetrics m;
    if (!d || !metrics(dc, &m))
        return 0;
    int width = 0, height = 0, shortened, empty = draw_nothing(s, n, r, flags, m.height);
    if (empty) return empty;
    if (flags & DT_ELLIPSIS && ellipsis_draw(dc, s, n, r, flags, &shortened)) return shortened;
    u32 *pixels = (flags & 0x400) ? NULL : wxe_dc_pixels(dc, &width, &height);
    Rect mapped;
    if (r && !(flags & 0x400)) {
        mapped = *r;
        if (!device_point(d, &mapped.left, &mapped.top) ||
            !device_point(d, &mapped.right, &mapped.bottom)) return 0;
        r = &mapped;
    }
    int result = draw_wide(d->surface, s, n, r, flags | face_flag(d), m.height - m.internal, pixels, width, height, width,
                           opaque_color(d, d->text), opaque_color(d, d->background), d->opaque == 2,
                           dc_bounds(d, width, height));
    if (!result && flags & 0x400 && n) result = estimate_text(s, n, r, flags, m.average, m.height);
    if (!result && pixels && (!d->surface || d->surface >= 0x40000000) && no_text_host() && s && r && n >= -1 && n <= 4096)
        result = draw_plain(s, n, r, flags, m.average, m.height, pixels, width, opaque_color(d, d->text),
                            opaque_color(d, d->background), d->opaque == 2, dc_bounds(d, width, height));
    if (pixels && result)
        wxe_dc_dirty(dc);
    return result;
}

#include "text32.h"
// TextOut takes a byte count in the A entry point and treats '&' literally.
// DT_NOCLIP measures a line anchored at (x,y) and clips to the DC only.
int WIN(TextOutW, 20) TextOutW(u32 dc, int x, int y, const u16 *s, int n) {
    if (!n) return context(dc) != NULL;
    if (n < 0 || !s) {
        SetLastError(87);
        return 0;
    }
    Context *d = context(dc);
    if (d && d->align) return ExtTextOutW(dc, x, y, 0, NULL, s, n, NULL);
    Rect line = {x, y, x, y};
    return DrawTextW(dc, s, n, &line, 0x920) != 0;
}

static int draw_ansi(u32 dc, const char *s, int n, Rect *r, u32 flags, int text_out) {
    // At most three UTF-8 bytes per UTF-16 unit. The host request limit
    // applies to the converted unit count, not the number of ACP bytes.
    enum { MAX_UNITS = 4096, MAX_BYTES = 3 * MAX_UNITS };
    if (n == -1 && s && !text_out) {
        for (n = 0; n <= MAX_BYTES && s[n]; ++n) {}
    }
    if (!r || n < 0 || n > MAX_BYTES || (!s && n)) {
        SetLastError(87);
        return 0;
    }
    if (!n) return text_out && context(dc) != NULL;
    // The mask service cannot return a rewritten ellipsized string.
    if ((flags & 0x10000) && (flags & 0xc000)) {
        SetLastError(50);
        return 0;
    }
    u16 local[128];
    int capacity = min_i(n, MAX_UNITS);
    u16 *wide = capacity <= 128 ? local : malloc(capacity * sizeof(u16));
    if (!wide) {
        SetLastError(8);
        return 0;
    }
    int units = MultiByteToWideChar(0, 0, s, n, wide, capacity);
    int result = 0;
    if (units > 0) {
        result = text_out ? TextOutW(dc, r->left, r->top, wide, units)
                          : DrawTextW(dc, wide, units, r, flags);
    }
    if (wide != local) free(wide);
    return result;
}

int WIN(DrawTextA, 20) DrawTextA(u32 dc, const char *s, int n, Rect *r, u32 flags) {
    return draw_ansi(dc, s, n, r, flags, 0);
}

int WIN(TextOutA, 20) TextOutA(u32 dc, int x, int y, const char *s, int n) {
    Rect line = {x, y, x, y};
    return draw_ansi(dc, s, n, &line, 0, 1);
}

#define DRAW_EX int WIN(DrawTextExW, 24)
#include "../gdi_draw_ex.h"

// Screen DCs ignore the output port and an initialization DEVMODE.
static u32 display_dc(const void *driver, const void *device, int wide) {
    u32 handle = display_dc_name(driver, device, wide) ? GetDC(0) : 0;
    if (handle) context(handle)->display = 1;
    return handle;
}

u32 WIN(CreateDCA, 16) CreateDCA(const char *driver, const char *device, const char *output, const void *mode) {
    (void)output;
    (void)mode;
    return display_dc(driver, device, 0);
}

u32 WIN(CreateDCW, 16) CreateDCW(const u16 *driver, const u16 *device, const u16 *output, const void *mode) {
    (void)output;
    (void)mode;
    return display_dc(driver, device, 1);
}

// An information context answers questions about the display.
u32 WIN(CreateICW, 16) CreateICW(const u16 *driver, const u16 *device, const u16 *output, const void *mode) {
    return CreateDCW(driver, device, output, mode);
}
u32 WIN(CreateICA, 16) CreateICA(const char *driver, const char *device, const char *output, const void *mode) {
    return CreateDCA(driver, device, output, mode);
}
// No display driver offers private escapes.
int WIN(DrawEscape, 16) DrawEscape(u32 dc, int escape, int bytes, const char *in) {
    return (void)escape, (void)bytes, (void)in, context(dc), 0;
}
// Only left-to-right layout exists.
u32 WIN(SetLayout, 8) SetLayout(u32 dc, u32 layout) {
    if (!context(dc)) return UINT32_MAX;
    if (!(layout & ~8u)) return 0; // LAYOUT_BITMAPORIENTATIONPRESERVED changes nothing
    SetLastError(50);
    return UINT32_MAX;
}

int WIN(GetStretchBltMode, 4) GetStretchBltMode(u32 dc) {
    Context *d = context(dc);
    return d ? d->stretch : 0;
}

// The screen uses direct colour and has no system palette.
u32 WIN(GetSystemPaletteEntries, 16) GetSystemPaletteEntries(u32 dc, u32 start, u32 count, void *out) {
    (void)start; (void)count; (void)out;
    if (!context(dc)) SetLastError(6);
    return 0;
}

int WIN(SetStretchBltMode, 8) SetStretchBltMode(u32 dc, int mode) {
    Context *d = context(dc);
    if (!d || mode < 1 || mode > 4) return 0;
    int old = d->stretch;
    d->stretch = mode;
    return old;
}

// RGB SRCCOPY uses point sampling with clipping in destination coordinates.
int WIN(StretchBlt, 44) StretchBlt(u32 dst, int x, int y, int w, int h, u32 src,
                                 int sx, int sy, int sw, int sh, u32 op) {
    if (w == sw && h == sh) return BitBlt(dst, x, y, w, h, src, sx, sy, op);
    if (op != 0xcc0020 || w <= 0 || h <= 0 || sw <= 0 || sh <= 0 ||
        !limited(x) || !limited(y) || !limited(sx) || !limited(sy) ||
        !limited(w) || !limited(h) || !limited(sw) || !limited(sh)) return 0;
    Context *to_dc = context(dst), *from_dc = context(src);
    if (!to_dc || !from_dc || !device_point(to_dc, &x, &y) || !device_point(from_dc, &sx, &sy)) return 0;
    int dw, dh, iw, ih;
    u32 *to = wxe_dc_pixels(dst, &dw, &dh);
    u32 *from = wxe_dc_pixels(src, &iw, &ih);
    if (!to || !from) return 0;
    u32 *snapshot = NULL;
    if (from == to) {
        snapshot = malloc(iw * ih * 4);
        if (!snapshot) return 0;
        __builtin_memcpy(snapshot, from, iw * ih * 4);
        from = snapshot;
    }
    Rect bounds = dc_bounds(to_dc, dw, dh);
    u32 kept = copied_bits(to_dc, from_dc);
    for (int j = max_i(0, bounds.top - y); j < min_i(h, bounds.bottom - y); ++j) {
        int row = sy + (int)((u32)j * sh / h);
        if ((u32)row >= (u32)ih) continue;
        for (int i = max_i(0, bounds.left - x); i < min_i(w, bounds.right - x); ++i) {
            int col = sx + (int)((u32)i * sw / w);
            if ((u32)col < (u32)iw)
                to[(j + y) * dw + i + x] = from[row * iw + col] & kept;
        }
    }
    if (snapshot) free(snapshot);
    return finish_blit(to_dc);
}

// Scale straight ARGB icon pixels. Planes select the mask, the image or both.
int wxe_draw_icon(uintptr_t dc, int x, int y, int w, int h, uintptr_t brush, u32 planes,
                  const u32 *pixels, u32 sw, u32 sh) {
    if (!pixels || !sw || !sh || w <= 0 || h <= 0 || !limited(x) || !limited(y) || !limited(w) || !limited(h)) return 0;
    Rect area = {x, y, x + w, y + h};
    if (brush && !FillRect(dc, &area, brush)) return 0;
    Context *d = context(dc);
    if (!d || !device_point(d, &x, &y)) return 0;
    int dw, dh;
    u32 *to = wxe_dc_pixels(dc, &dw, &dh);
    if (!to) return 0;
    Rect bounds = dc_bounds(d, dw, dh);
    for (int j = max_i(0, bounds.top - y); j < min_i(h, bounds.bottom - y); ++j)
        for (int i = max_i(0, bounds.left - x); i < min_i(w, bounds.right - x); ++i) {
            u32 src = pixels[((u32)j * sh / (u32)h) * sw + (u32)i * sw / (u32)w];
            u32 *out = to + (j + y) * dw + i + x, a = src >> 24, old = *out;
            if (planes == 1) *out = a ? 0 : 0xffffff;
            else if (planes == 2) *out = src;
            else if (a) {
                u32 mixed = (a + ((old >> 24) * (255 - a) + 127) / 255) << 24;
                for (u32 shift = 0; shift < 24; shift += 8)
                    mixed |= ((src >> shift & 255) * a + (old >> shift & 255) * (255 - a) + 127) / 255 << shift;
                *out = mixed;
            }
        }
    return finish_blit(d);
}

// Uncompressed 24 and 32-bit rows with point sampling. An unscaled frame that
// covers the client area goes to the window host without a canvas copy.
int WIN(StretchDIBits, 52)
StretchDIBits(u32 dc, int x, int y, int w, int h, int sx, int sy, int sw, int sh,
              const u8 *bits, const u32 *info, u32 usage, u32 op) {
    Context *d = context(dc);
    u32 depth = info ? info[3] >> 16 : 0;
    int columns = info ? (int)info[1] : 0, rows = info ? (int)info[2] : 0, down = rows < 0;
    // BI_BITFIELDS with the usual masks describes the same pixels.
    int plain = info && info[0] >= 40 && (!info[4] || (info[4] == 3 && depth == 32 && info[10] == 0xff0000 &&
                                                      info[11] == 0xff00 && info[12] == 0xff));
    if (down) rows = -rows;
    if (!d || !bits || usage || op != 0xcc0020 || !plain || (depth != 24 && depth != 32) || w <= 0 || h <= 0 ||
        sw <= 0 || sh <= 0 || sx < 0 || sy < 0 || columns <= 0 || columns > 8192 || rows <= 0 || rows > 8192 ||
        sw > columns - sx || sh > rows - sy || !limited(x) || !limited(y) || !limited(w) || !limited(h) ||
        !device_point(d, &x, &y)) {
        SetLastError(87);
        return 0;
    }
    if (depth == 32 && down && !x && !y && !sx && !sy && w == sw && h == sh && w == columns &&
        !d->local_pixels && !d->bitmap && !d->clipped && d->owner && send_frame(d->surface, w, h, (const u32 *)bits)) {
        // The frame replaced everything this thread had drawn before.
        discard_canvas(d->surface);
        wxe_window_drawn(d->owner);
        return sh;
    }
    int dw, dh;
    u32 *to = wxe_dc_pixels(dc, &dw, &dh);
    if (!to) return 0;
    u32 size = depth / 8, stride = (columns * size + 3) & ~3u;
    Rect bounds = dc_bounds(d, dw, dh);
    for (int j = max_i(0, bounds.top - y); j < min_i(h, bounds.bottom - y); ++j) {
        int v = (int)((u32)j * sh / h);
        const u8 *line = bits + stride * (sy + (down ? v : sh - 1 - v));
        u32 *out = to + (j + y) * dw + x;
        for (int i = max_i(0, bounds.left - x); i < min_i(w, bounds.right - x); ++i) {
            const u8 *p = line + (sx + (int)((u32)i * sw / w)) * size;
            out[i] = p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (!d->lent ? 0xff000000 : size == 4 ? (u32)p[3] << 24 : 0);
        }
    }
    finish_blit(d);
    return sh;
}
#include "private_fonts.h"
#include "shapes32.h"
#include "draw_state32.h"

// The display has no hardware ramp. Report the identity and refuse a change,
// so programs correct brightness in their own shaders.
int WIN(GetDeviceGammaRamp, 8) GetDeviceGammaRamp(u32 dc, u16 *ramp) {
    (void)dc;
    if (!ramp) return 0;
    for (u32 i = 0; i < 768; ++i) ramp[i] = (u16)((i & 255) * 257);
    return 1;
}
int WIN(SetDeviceGammaRamp, 8) SetDeviceGammaRamp(u32 dc, const u16 *ramp) { return (void)dc, (void)ramp, 0; }
// No device context has a color profile. Colors are sRGB.
int WIN(GetICMProfileW, 12) GetICMProfileW(u32 dc, u32 *units, u16 *name) {
    (void)dc, (void)name;
    SetLastError(units ? 2 : 87); // ERROR_FILE_NOT_FOUND
    return 0;
}
