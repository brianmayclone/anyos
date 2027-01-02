// SPDX-License-Identifier: MIT
// PE32 memory DCs use the same top-down pixels as owner-drawn buttons.
// The default bitmap is private to the DC. Application HBITMAPs remain
// independently owned and become deletable again on deselection.
#pragma once

u32 wxe_create_bitmap(u32 w, u32 h);
int wxe_bind_bitmap(u32 dc, u32 old, u32 next, u32 **pixels, u32 *width, u32 *height);

// A saved selection still belongs to this DC. Keep its binding until
// the last referencing level and active selection have both gone away.
static int saved_bitmap(Context *d, u32 h) {
    for (unsigned i = 0; i < d->depth; ++i)
        if (d->saved[i].bitmap == h) return 1;
    return 0;
}

extern int wxe_bitmap_lent(u32);
extern DibMirror *wxe_bitmap_mirror(u32);
static u32 select_bitmap_locked(Context *d, u32 bitmap) {
    u32 old = d->bitmap;
    if (!old) {
        SetLastError(6);
        return 0;
    }
    if (old == bitmap) return old;
    if (!wxe_bind_bitmap(d->handle, old == DEFAULT_BITMAP || saved_bitmap(d, old) ? 0 : old,
                         bitmap == DEFAULT_BITMAP ? 0 : bitmap,
                         &d->local_pixels, &d->width, &d->height)) return 0;
    if (bitmap == DEFAULT_BITMAP) {
        d->local_pixels = &d->stock_pixel;
        d->width = d->height = 1;
    }
    d->bitmap = bitmap;
    d->mirror = bitmap != DEFAULT_BITMAP ? wxe_bitmap_mirror(bitmap) : NULL;
    d->lent = bitmap != DEFAULT_BITMAP && wxe_bitmap_lent(bitmap);
    return old;
}

static u32 select_bitmap(Context *d, u32 bitmap) {
    enter_dc();
    u32 old = select_bitmap_locked(d, bitmap);
    leave_dc();
    return old;
}

static void discard_levels(Context *d, unsigned depth) {
    while (d->depth > depth) {
        u32 h = d->saved[--d->depth].bitmap;
        if (h && h != DEFAULT_BITMAP && h != d->bitmap && !saved_bitmap(d, h))
            wxe_bind_bitmap(d->handle, h, 0, NULL, NULL, NULL);
    }
}

int WIN(SaveDC, 4) SaveDC(u32 dc) {
    Context *d = context(dc);
    if (!d) return 0;
    if (d->depth == sizeof d->saved / sizeof d->saved[0]) {
        SetLastError(8);
        return 0;
    }
    enter_dc();
    d->saved[d->depth++] = (SavedDC){d->font, d->brush, d->pen, d->bitmap, d->text,
                                    d->background, d->dc_brush, d->dc_pen, d->opaque, d->stretch, d->brush_origin, d->palette,
                                    d->window_org, d->viewport_org, d->position, d->align,
                                    d->clip, d->clipped, d->rop, d->fill_mode, d->hole};
    leave_dc();
    return d->depth;
}

int WIN(RestoreDC, 8) RestoreDC(u32 dc, int level) {
    Context *d = context(dc);
    if (!d) return 0;
    unsigned index = level < 0 ? d->depth + (unsigned)level : (unsigned)level - 1;
    if (index >= d->depth) {
        SetLastError(87);
        return 0;
    }
    SavedDC s = d->saved[index];
    enter_dc();
    if (s.bitmap && !select_bitmap_locked(d, s.bitmap)) {
        leave_dc();
        return 0;
    }
    d->font = s.font;
    d->brush = s.brush;
    d->palette = s.palette;
    d->window_org = s.window_org;
    d->viewport_org = s.viewport_org;
    d->pen = s.pen;
    d->text = s.text;
    d->background = s.background;
    d->dc_brush = s.dc_brush;
    d->dc_pen = s.dc_pen;
    d->opaque = s.opaque;
    d->stretch = s.stretch;
    d->brush_origin = s.brush_origin;
    d->position = s.position;
    d->align = s.align;
    d->clip = s.clip;
    d->hole = s.hole;
    d->clipped = s.clipped;
    d->rop = s.rop;
    d->fill_mode = s.fill_mode;
    discard_levels(d, index);
    collect_dialog_fonts();
    leave_dc();
    return 1;
}

u32 WIN(CreateCompatibleDC, 4) CreateCompatibleDC(u32 source) {
    Context *src = source ? context(source) : NULL;
    if (source && !src) return 0;
    // Keep a surface for font metrics only. Pixel access never borrows
    // the source window's buffer, including after the window is destroyed.
    u32 handle = allocate_dc(0, src ? src->surface : wxe_call(0x118, 0, 0, 0, 0));
    if (!handle) return 0;
    Context *d = contexts + (handle & 31);
    enter_dc();
    d->bitmap = DEFAULT_BITMAP;
    d->stock_pixel = 0xff000000;
    d->local_pixels = &d->stock_pixel;
    d->width = d->height = 1;
    leave_dc();
    return handle;
}

u32 WIN(CreateCompatibleBitmap, 12) CreateCompatibleBitmap(u32 dc, int w, int h) {
    if (!context(dc)) return 0;
    if (!w || !h) w = h = 1;
    return wxe_create_bitmap(w, h);
}

int WIN(DeleteDC, 4) DeleteDC(u32 handle) {
    Context *d = context(handle);
    if (!d || (!d->display && !select_bitmap(d, DEFAULT_BITMAP))) return 0;
    if (d->display) flush_window(d->surface);
    enter_dc();
    discard_levels(d, 0);
    *d = (Context){0};
    collect_dialog_fonts();
    leave_dc();
    return 1;
}

void wxe_release_thread_dcs(void) {
    // Drop display selections (including saved levels) on thread exit.
    // Memory DCs also need DeleteDC to release their bitmap bindings.
    u32 handles[sizeof contexts / sizeof contexts[0]], tid = current_tid();
    unsigned n = 0;
    enter_dc();
    for (unsigned i = 0; i < sizeof contexts / sizeof contexts[0]; ++i) {
        if (contexts[i].tid != tid) continue;
        if (contexts[i].bitmap)
            handles[n++] = contexts[i].handle;
        else
            contexts[i] = (Context){0};
    }
    collect_dialog_fonts();
    leave_dc();
    while (n) DeleteDC(handles[--n]);
    discard_canvas(0);
}

u32 WIN(GetPixel, 12) GetPixel(u32 dc, int x, int y) {
    Context *d = context(dc);
    if (!d || !device_point(d, &x, &y)) return UINT32_MAX;
    int w, h;
    u32 *pixels = wxe_dc_pixels(dc, &w, &h);
    if (!pixels || !clip_contains(dc_bounds(d, w, h), &d->hole, x, y)) return UINT32_MAX;
    return swap_rb(pixels[y * w + x]);
}

// A thread without the window's message loop never reaches a later flush.
// Its frames become visible at once, like a copy to the screen in Windows.
u32 __stdcall GetWindowThreadProcessId(uintptr_t, u32 *);
static int send_frame(u32 window, u32 w, u32 h, const u32 *pixels);
static void keep_frame(u32 dc, u32 window, const u32 *frame, int w, int h);
static int presents(const Context *d) {
    if (d->local_pixels || d->bitmap || !d->owner) return 0;
    u32 owner = GetWindowThreadProcessId(d->owner, NULL);
    return owner && owner != current_tid();
}
static int finish_blit(Context *d) {
    wxe_dc_dirty(d->handle);
    if (d->local_pixels) return 1;
    return presents(d) ? flush_window(d->surface) : 1;
}

// A copy takes alpha only from one section to another. Every other surface
// here is opaque, where Windows has 0 in the fourth byte.
static u32 copied_bits(const Context *to, const Context *from) {
    return to->lent && !from->lent ? 0xffffff : UINT32_MAX;
}
// BeginPaint stores non-overlapping bands from left to right. Walk each
// destination row in copy order so a self-blit never reads a previous write.
static int copy_span(const Context *d, int y, int left, int right, int reverse,
                     unsigned *at, int *start, int *end) {
    unsigned n = d->painting ? d->paint_count : 0;
    Rect cut = d->hole.cut;
    int split = d->hole.set && cut.top <= y && y < cut.bottom && left < cut.right && cut.left < right;
    // Visit both sides of each span in copy order. A rightward self-blit
    // must read the source for the right side before writing the left.
    unsigned steps = (n ? n : 1) * (split ? 2 : 1);
    while (*at < steps) {
        unsigned index = (*at)++;
        if (reverse) index = steps - 1 - index;
        *start = left;
        *end = right;
        if (n) {
            Rect part = paint_parts[d - contexts][split ? index / 2 : index];
            if (y < part.top || y >= part.bottom) continue;
            *start = max_i(left, part.left);
            *end = min_i(right, part.right);
        }
        if (split) {
            if (index & 1) *start = max_i(*start, cut.right);
            else *end = min_i(*end, cut.left);
        }
        if (*start < *end) return 1;
    }
    return 0;
}
int WIN(BitBlt, 36) BitBlt(u32 dst, int x, int y, int w, int h, u32 src, int sx, int sy, u32 op) {
    if (op != 0xcc0020 && op != 0x8800c6 && op != 0xee0086 && op != 0x660046) {
        SetLastError(50);
        return 0;
    }
    if (w <= 0 || h <= 0 || !limited(w) || !limited(h) || !limited(x) ||
        !limited(y) || !limited(sx) || !limited(sy)) {
        SetLastError(87);
        return 0;
    }
    Context *d = context(dst);
    if (!d) return 0;
    if (op == 0xcc0020 && !x && !y && !sx && !sy && !d->clipped && !d->hole.set && !d->painting && presents(d)) {
        // Pass a complete frame on directly. The service rejects any size
        // other than the client area, which then takes the general path.
        enter_dc();
        Context *s = contexts + (src & 31);
        int whole = src && s->handle == src && s->local_pixels && s->width == (u32)w && s->height == (u32)h;
        const u32 *frame = s->local_pixels;
        if (whole) wxe_dib_load(s->mirror);
        leave_dc();
        if (whole && !updates_locked(d->surface) && !canvas_has_caret(d->surface) && send_frame(d->surface, w, h, frame)) {
            keep_frame(dst, d->surface, frame, w, h);
            return 1;
        }
    }
    int dw, dh, sw, sh;
    u32 *to = wxe_dc_pixels(dst, &dw, &dh);
    if (!to && !draws_nothing(d)) return 0;
    // A worker can render a cached bitmap prepared on the UI thread.
    // Pin the selection against SelectObject, RestoreDC and DeleteDC
    // through the copy. Never borrow another thread's window canvas.
    enter_dc();
    Context *source = contexts + (src & 31);
    if (!src || source->handle != src || !device_point(d, &x, &y) || !device_point(source, &sx, &sy)) {
        leave_dc();
        return 0;
    }
    int foreign = source->tid != current_tid();
    u32 *from;
    if (foreign) {
        if (!src || source->handle != src || !source->bitmap ||
            source->bitmap == DEFAULT_BITMAP || !source->local_pixels) {
            leave_dc();
            SetLastError(6);
            return 0;
        }
        wxe_dib_load(source->mirror);
        from = source->local_pixels;
        sw = source->width;
        sh = source->height;
    } else {
        leave_dc();
        from = wxe_dc_pixels(src, &sw, &sh);
        if (!from) return 0;
    }
    if (!to) {
        if (foreign) leave_dc();
        return 1;
    }
    // Clip in copy-relative coordinates to preserve source alignment.
    Rect bounds = dc_bounds(d, dw, dh);
    int l = max_i(0, max_i(bounds.left - x, -sx)), r = min_i(w, min_i(bounds.right - x, sw - sx));
    int t = max_i(0, max_i(bounds.top - y, -sy)), b = min_i(h, min_i(bounds.bottom - y, sh - sy));
    if (l >= r || t >= b) {
        if (foreign) leave_dc();
        return 1;
    }
    extern int wxe_bitmap_mono(u32);
    u32 kept = copied_bits(d, source);
    int sm = wxe_bitmap_mono(source->bitmap), dm = wxe_bitmap_mono(d->bitmap);
    // Overlapping copies read the original pixels even for self-blits.
    int reverse = to == from && y > sy;
    for (int i = 0; i < b - t; ++i) {
        int row_index = reverse ? b - 1 - i : t + i;
        unsigned at = 0;
        int start, end, backward = to == from && x > sx;
        while (copy_span(d, y + row_index, x + l, x + r, backward, &at, &start, &end)) {
            u32 *out = to + (y + row_index) * dw + start;
            const u32 *in = from + (sy + row_index) * sw + (sx + (start - x));
            if (sm == dm && op == 0xcc0020 && kept == UINT32_MAX) {
                __builtin_memmove(out, in, (end - start) * sizeof(*out));
                continue;
            }
            for (int j = 0; j < end - start; ++j) {
                int k = backward ? end - start - j - 1 : j;
                u32 v = in[k];
                if (sm && !dm)
                    v = 0xff000000 | swap_rb((v & 0xffffff) ? d->background : d->text);
                if (!sm && dm)
                    v = swap_rb(v) == source->background ? 0xffffffff : 0xff000000;
                if (op == 0x8800c6) v &= out[k]; // SRCAND
                if (op == 0xee0086) v |= out[k]; // SRCPAINT
                if (op == 0x660046) v ^= out[k]; // SRCINVERT
                out[k] = d->lent ? v & 0xffffff : v | 0xff000000;
            }
        }
    }
    if (foreign) leave_dc();
    return finish_blit(d);
}

u32 WIN(CreateDIBitmap, 24)
CreateDIBitmap(u32 dc, const u8 *header, u32 init, const u8 *bits, const u8 *info, u32 usage) {
    extern u32 wxe_create_dibitmap(const u8 *, u32, const u8 *, const u8 *, u32);
    if (dc && !context(dc)) return 0;
    return wxe_create_dibitmap(header, init, bits, info, usage);
}

// msimg32. The last argument is a BLENDFUNCTION passed by value: operation,
// flags, constant alpha and AC_SRC_ALPHA for premultiplied source pixels.
int WIN(AlphaBlend, 44) AlphaBlend(u32 dst, int x, int y, int w, int h, u32 src, int sx, int sy,
                                   int sw, int sh, u32 function) {
    if ((function & 0xfe00ffffu) || w <= 0 || h <= 0 || sw <= 0 || sh <= 0 || !limited(x) || !limited(y) ||
        !limited(w) || !limited(h) || !limited(sx) || !limited(sy) || !limited(sw) || !limited(sh)) {
        SetLastError(87);
        return 0;
    }
    Context *d = context(dst), *s = context(src);
    if (!d || !s || !device_point(d, &x, &y) || !device_point(s, &sx, &sy)) return 0;
    int dw, dh, iw, ih;
    u32 *to = wxe_dc_pixels(dst, &dw, &dh);
    const u32 *from = wxe_dc_pixels(src, &iw, &ih);
    if (!to || !from) return 0;
    // The source rectangle must lie inside its bitmap.
    if (sx < 0 || sy < 0 || sw > iw - sx || sh > ih - sy) {
        SetLastError(87);
        return 0;
    }
    u32 *snapshot = NULL;
    if (from == to) {
        snapshot = malloc(iw * ih * 4);
        if (!snapshot) return 0;
        __builtin_memcpy(snapshot, from, iw * ih * 4);
        from = snapshot;
    }
    u32 alpha = function >> 16 & 255, premultiplied = function >> 24, opaque = d->local_pixels ? 0 : 0xff000000;
    Rect bounds = overlap(dc_bounds(d, dw, dh), (Rect){x, y, x + w, y + h});
    for (int j = bounds.top; j < bounds.bottom; ++j) {
        const u32 *line = from + (sy + (int)((u32)(j - y) * sh / h)) * iw + sx;
        u32 *out = to + j * dw;
        unsigned at = 0;
        int start, end;
        while (copy_span(d, j, bounds.left, bounds.right, 0, &at, &start, &end)) {
            for (int i = start; i < end; ++i) {
                u32 pixel = line[(u32)(i - x) * sw / w], old = out[i], mixed = 0;
                u32 rest = 255 - (premultiplied ? ((pixel >> 24) * alpha + 127) / 255 : alpha);
                for (u32 shift = 0; shift < 32; shift += 8) {
                    u32 c = ((pixel >> shift & 255) * alpha + (old >> shift & 255) * rest + 127) / 255;
                    mixed |= (c > 255 ? 255 : c) << shift;
                }
                out[i] = mixed | opaque;
            }
        }
    }
    if (snapshot) free(snapshot);
    return finish_blit(d);
}
