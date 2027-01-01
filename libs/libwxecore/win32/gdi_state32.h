// SPDX-License-Identifier: MIT
// PE32 GDI queries use live slots, including stock objects. Bounds stay in
// device coordinates until queried, so changing an origin does not move ink.
#pragma once

u32 WIN(GetObjectType, 4) GetObjectType(u32 h) {
    if (!h) { SetLastError(6); return 0; }
    if (h == DEFAULT_BITMAP || ((h >> 24) == 0x57 && get_object(h, 0, NULL, 1))) return 7;
    u32 type = 0;
    enter_dc();
    Context *d = contexts + (h & 31);
    if (d->handle == h) type = d->bitmap ? 10 : 3;
    else if (pen_object(h)) type = 1;
    else if (stock_brush(h) || brush(h)) type = 2;
    else if (lookup_palette(h)) type = 5;
    else if (font_object(h)) type = 6;
    else if (lookup_region(h)) type = 8;
    else if (wmf_lookup(h)) type = 9;
    leave_dc();
    if (!type) SetLastError(6);
    return type;
}

u32 WIN(GetLayout, 4) GetLayout(u32 dc) {
    // SetLayout accepts only left-to-right mapping on these surfaces.
    return context(dc) ? 0 : UINT32_MAX;
}

static int bounds_set(Rect r) { return r.left < r.right && r.top < r.bottom; }

static void merge_bounds(Context *d, Rect r) {
    if (!bounds_set(r)) return;
    Rect old = d->bounds;
    d->bounds = bounds_set(old)
        ? (Rect){min_i(old.left, r.left), min_i(old.top, r.top),
                 max_i(old.right, r.right), max_i(old.bottom, r.bottom)}
        : r;
}

static void collect_rect(Context *d, Rect area) {
    if (d->collect_bounds) merge_bounds(d, area);
}

u32 WIN(SetBoundsRect, 12) SetBoundsRect(u32 dc, const Rect *box, u32 flags) {
    Context *d = context(dc);
    if (!d) return 0;
    if ((flags & ~15u) || (flags & 12) == 12) { SetLastError(87); return 0; }
    Rect add = {0};
    if (box && (flags & 2)) {
        add = *box;
        if (!device_point(d, &add.left, &add.top) || !device_point(d, &add.right, &add.bottom)) {
            SetLastError(87);
            return 0;
        }
    }
    u32 old = (bounds_set(d->bounds) ? 3 : 1) | (d->collect_bounds ? 4 : 8);
    if (flags & 1) d->bounds = (Rect){0};
    if (flags & 2) merge_bounds(d, add);
    if (flags & 12) d->collect_bounds = !!(flags & 4);
    return old;
}

u32 WIN(GetBoundsRect, 12) GetBoundsRect(u32 dc, Rect *out, u32 flags) {
    Context *d = context(dc);
    if (!d) return 0;
    if (!out || (flags & ~1u)) { SetLastError(87); return 0; }
    Rect r = d->bounds;
    u32 status = bounds_set(r) ? 3 : 1;
    if (status == 3) {
        u32 dx = (u32)d->window_org.x - d->viewport_org.x;
        u32 dy = (u32)d->window_org.y - d->viewport_org.y;
        r.left += dx; r.right += dx;
        r.top += dy; r.bottom += dy;
    }
    *out = r;
    if (flags & 1) d->bounds = (Rect){0};
    return status;
}
