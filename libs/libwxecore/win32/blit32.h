// SPDX-License-Identifier: MIT
// PE32 memory DCs use the same top-down pixels as owner-drawn buttons.
// The default bitmap is private to the DC. Application HBITMAPs remain
// independently owned and become deletable again on deselection.
#pragma once

u32 wxe_create_bitmap(u32 w, u32 h);
int wxe_bind_bitmap(u32 dc, u32 old, u32 next, u32 **pixels, u32 *width, u32 *height);

static u32 select_bitmap(Context *d, u32 bitmap) {
    u32 old = d->bitmap;
    if (!old) {
        SetLastError(6);
        return 0;
    }
    if (old == bitmap) return old;
    if (!wxe_bind_bitmap(d->handle, old == DEFAULT_BITMAP ? 0 : old,
                         bitmap == DEFAULT_BITMAP ? 0 : bitmap,
                         &d->local_pixels, &d->width, &d->height)) return 0;
    if (bitmap == DEFAULT_BITMAP) {
        d->local_pixels = &d->stock_pixel;
        d->width = d->height = 1;
    }
    d->bitmap = bitmap;
    return old;
}

u32 WIN(CreateCompatibleDC, 4) CreateCompatibleDC(u32 source) {
    Context *src = source ? context(source) : NULL;
    if (source && !src) return 0;
    // Keep a surface for font metrics only. Pixel access never borrows
    // the source window's buffer, including after the window is destroyed.
    u32 handle = allocate_dc(0, src ? src->surface : wxe_call(0x118, 0, 0, 0, 0));
    if (!handle) return 0;
    Context *d = contexts + (handle & 31);
    d->bitmap = DEFAULT_BITMAP;
    d->stock_pixel = 0xff000000;
    d->local_pixels = &d->stock_pixel;
    d->width = d->height = 1;
    return handle;
}

u32 WIN(CreateCompatibleBitmap, 12) CreateCompatibleBitmap(u32 dc, int w, int h) {
    if (!context(dc)) return 0;
    if (!w || !h) w = h = 1;
    return wxe_create_bitmap(w, h);
}

int WIN(DeleteDC, 4) DeleteDC(u32 handle) {
    Context *d = context(handle);
    if (!d || !select_bitmap(d, DEFAULT_BITMAP)) return 0;
    enter_dc();
    *d = (Context){0};
    leave_dc();
    return 1;
}

void wxe_release_thread_dcs(void) {
    // Collect only this exiting thread's memory DCs. DeleteDC unbinds
    // application-owned bitmaps outside the DC table lock.
    u32 handles[sizeof contexts / sizeof contexts[0]], tid = current_tid();
    unsigned n = 0;
    enter_dc();
    for (unsigned i = 0; i < sizeof contexts / sizeof contexts[0]; ++i)
        if (contexts[i].tid == tid && contexts[i].bitmap)
            handles[n++] = contexts[i].handle;
    leave_dc();
    while (n) DeleteDC(handles[--n]);
}

u32 WIN(GetPixel, 12) GetPixel(u32 dc, int x, int y) {
    int w, h;
    u32 *pixels = wxe_dc_pixels(dc, &w, &h);
    if (!pixels || (u32)x >= (u32)w || (u32)y >= (u32)h) return UINT32_MAX;
    return swap_rb(pixels[y * w + x]);
}

int WIN(BitBlt, 36) BitBlt(u32 dst, int x, int y, int w, int h, u32 src, int sx, int sy, u32 op) {
    if (op != 0x00cc0020) { // SRCCOPY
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
    int dw, dh, sw, sh;
    u32 *to = wxe_dc_pixels(dst, &dw, &dh);
    u32 *from = wxe_dc_pixels(src, &sw, &sh);
    if (!to || !from) return 0;
    // Clip in copy-relative coordinates to preserve source alignment.
    int l = max_i(0, max_i(-x, -sx)), r = min_i(w, min_i(dw - x, sw - sx));
    int t = max_i(0, max_i(-y, -sy)), b = min_i(h, min_i(dh - y, sh - sy));
    if (l >= r || t >= b) return 1;
    // Overlapping copies read the original pixels even for self-blits.
    int reverse = to == from && y > sy;
    for (int i = 0; i < b - t; ++i) {
        int row_index = reverse ? b - 1 - i : t + i;
        u32 *out = to + (y + row_index) * dw + (x + l);
        const u32 *in = from + (sy + row_index) * sw + (sx + l);
        __builtin_memmove(out, in, (r - l) * sizeof(*out));
    }
    if (!d->local_pixels) wxe_dc_dirty();
    return 1;
}
