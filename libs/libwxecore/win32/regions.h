// SPDX-License-Identifier: MIT
// Regions have signed 27-bit coordinates and a lifetime independent of any DC.
// A region is one rectangle or a sorted list of disjoint ones.
typedef struct {
    u32 id;
    Rect box;
    Rect *parts;     // NULL for one rectangle or none
    unsigned count;  // of the parts
    int transferring;
} Region;
static Region regions[256];
static u32 region_serial;

static void *band_alloc(size_t bytes) { return malloc(bytes); }
static void band_free(void *p) { free(p); }
#include "../region_bands.h"

static Region *lookup_region(u32 h) {
    Region *r = regions + (h & 255);
    return h && r->id == h && !r->transferring ? r : NULL;
}
static Region *require_region(u32 h) {
    Region *r = lookup_region(h);
    if (!r) SetLastError(6);
    return r;
}
static int region_coord(int64_t v) { return v >= -0x4000000 && v < 0x4000000; }
static int region_bounds(Rect *box, int l, int t, int r, int b) {
    if (!region_coord(l) || !region_coord(t) || !region_coord(r) || !region_coord(b)) {
        SetLastError(87);
        return 0;
    }
    *box = l == r || t == b ? (Rect){0} : (Rect){min_i(l, r), min_i(t, b), max_i(l, r), max_i(t, b)};
    return 1;
}
static int region_kind(const Region *r) { return r->parts ? 3 : r->box.left < r->box.right ? 2 : 1; }
static const Rect *region_list(const Region *r, unsigned *count) {
    *count = r->parts ? r->count : r->box.left < r->box.right;
    return r->parts ? r->parts : &r->box;
}
static void set_region(Region *r, Rect box, Rect *parts, unsigned count) {
    free(r->parts);
    r->box = box;
    r->parts = parts;
    r->count = count;
}

u32 WIN(CreateRectRgn, 16) CreateRectRgn(int l, int t, int r, int b) {
    Region value = {0};
    if (!region_bounds(&value.box, l, t, r, b)) return 0;
    enter_dc();
    for (unsigned i = 0; i < 256; ++i) {
        if (regions[i].id) continue;
        value.id = 0x56000000 | ((++region_serial & 0xffff) << 8) | i;
        regions[i] = value;
        break;
    }
    leave_dc();
    if (!value.id) SetLastError(8);
    return value.id;
}
u32 WIN(CreateRectRgnIndirect, 4) CreateRectRgnIndirect(const Rect *r) {
    return r ? CreateRectRgn(r->left, r->top, r->right, r->bottom) : 0;
}

int WIN(SetRectRgn, 20) SetRectRgn(u32 h, int l, int t, int r, int b) {
    Rect box;
    enter_dc();
    Region *obj = require_region(h);
    int ok = obj && region_bounds(&box, l, t, r, b);
    if (ok) set_region(obj, box, NULL, 0);
    leave_dc();
    return ok;
}

int WIN(GetRgnBox, 8) GetRgnBox(u32 h, Rect *out) {
    if (!out) return 0;
    enter_dc();
    Region *obj = require_region(h);
    int kind = obj ? region_kind(obj) : 0;
    if (obj) *out = obj->box;
    leave_dc();
    return kind;
}
int WIN(CombineRgn, 16) CombineRgn(u32 dest, u32 first, u32 second, int mode) {
    if (mode < 1 || mode > 5) {
        SetLastError(87);
        return 0;
    }
    enter_dc();
    Region *to = require_region(dest), *a = require_region(first), *b = mode == 5 ? NULL : require_region(second);
    int kind = 0;
    if (to && a && (b || mode == 5)) {
        unsigned count[2] = {0}, n;
        const Rect *const src[2] = {region_list(a, count), b ? region_list(b, count + 1) : NULL};
        Rect *out = combine_bands(src, count, mode, &n);
        if (out) {
            Rect box = band_bounds(out, n);
            if (n <= 1) band_free(out);
            set_region(to, box, n > 1 ? out : NULL, n > 1 ? n : 0);
            kind = region_kind(to);
        } else SetLastError(8);
    }
    leave_dc();
    return kind;
}
int WIN(OffsetRgn, 12) OffsetRgn(u32 h, int dx, int dy) {
    enter_dc();
    Region *r = require_region(h);
    int kind = r ? region_kind(r) : 0;
    if (kind > 1) {
        if (!region_coord((int64_t)r->box.left + dx) || !region_coord((int64_t)r->box.right + dx) ||
            !region_coord((int64_t)r->box.top + dy) || !region_coord((int64_t)r->box.bottom + dy)) {
            SetLastError(87);
            kind = 0;
        }
        for (unsigned i = 0; kind && i <= r->count; ++i) {
            Rect *part = i < r->count ? r->parts + i : &r->box;
            part->left += dx;
            part->right += dx;
            part->top += dy;
            part->bottom += dy;
        }
    }
    leave_dc();
    return kind;
}
int WIN(RectInRegion, 8) RectInRegion(u32 h, const Rect *test) {
    int hit = 0;
    enter_dc();
    Region *r = test ? require_region(h) : NULL;
    unsigned n = 0;
    const Rect *parts = r ? region_list(r, &n) : NULL;
    for (unsigned i = 0; i < n && !hit; ++i)
        hit = max_i(parts[i].left, test->left) < min_i(parts[i].right, test->right) &&
              max_i(parts[i].top, test->top) < min_i(parts[i].bottom, test->bottom);
    leave_dc();
    return hit;
}
int WIN(PtInRegion, 12) PtInRegion(u32 h, int x, int y) {
    return x < 0x7fffffff && y < 0x7fffffff && RectInRegion(h, &(Rect){x, y, x + 1, y + 1});
}
typedef struct {
    u32 size, type, count, bytes;
    Rect bounds;
    Rect parts[];
} RegionData;
u32 WIN(GetRegionData, 12) GetRegionData(u32 h, u32 bytes, RegionData *out) {
    enter_dc();
    Region *r = require_region(h);
    unsigned n = 0;
    const Rect *parts = r ? region_list(r, &n) : NULL;
    u32 size = r ? sizeof *out + n * sizeof *parts : 0;
    if (out && bytes < size) {
        SetLastError(122);
        size = 0;
    } else if (out && r) {
        *out = (RegionData){sizeof *out, 1, n, n * sizeof *parts, r->box}; // RDH_RECTANGLES
        for (unsigned i = 0; i < n; ++i) out->parts[i] = parts[i];
    }
    leave_dc();
    return size;
}

// The window host receives a snapshot of one rectangle.
int WIN(SetWindowRgn, 12) SetWindowRgn(u32 hwnd, u32 h, int redraw) {
    if (!hwnd) { SetLastError(1400); return 0; }
    u32 flags = 4 | (!!redraw << 1);
    if (!h) return wxe_call(0x166, hwnd, flags, 0, 0);
    enter_dc();
    Region *obj = require_region(h);
    if (obj) obj->transferring = 1;
    leave_dc();
    if (!obj) return 0;
    int ok = wxe_call(0x166, hwnd, flags | 1, U(&obj->box), 0);
    enter_dc();
    if (ok) {
        set_region(obj, (Rect){0}, NULL, 0);
        obj->id = 0;
    }
    obj->transferring = 0;
    leave_dc();
    return ok;
}

int WIN(GetWindowRgn, 8) GetWindowRgn(u32 hwnd, u32 h) {
    Rect box;
    if (!hwnd || !wxe_call(0x166, hwnd, 8, U(&box), 0)) return 0;
    if (!SetRectRgn(h, box.left, box.top, box.right, box.bottom)) return 0;
    return box.left == box.right || box.top == box.bottom ? 1 : 2;
}

u32 WIN(WindowFromDC, 4) WindowFromDC(u32 dc) {
    Context *d = context(dc);
    if (!d || d->bitmap || d->local_pixels) return 0;
    return d->owner ? d->owner : 1; // GetDesktopWindow
}
// SYSRGN is the visible part of a DC in screen coordinates. The host clips a
// window behind others itself, so its whole client area counts as visible.
int WIN(GetRandomRgn, 12) GetRandomRgn(u32 dc, u32 h, int which) {
    int __stdcall GetClientRect(u32, void *);
    int __stdcall ClientToScreen(u32, void *);
    Context *d = context(dc);
    if (!d) return -1;
    if (which != 4) return 0; // no clip region is selected
    Rect box = screen_rect();
    if (d->bitmap || d->local_pixels) box = (Rect){0, 0, (int)d->width, (int)d->height};
    else if (d->owner) {
        Point at = {0, 0};
        if (!GetClientRect(d->owner, &box) || !ClientToScreen(d->owner, &at)) return -1;
        box = (Rect){at.x, at.y, at.x + box.right, at.y + box.bottom};
    }
    return SetRectRgn(h, box.left, box.top, box.right, box.bottom) ? 1 : -1;
}

