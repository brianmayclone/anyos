// SPDX-License-Identifier: MIT
// PE32 point sampling for stretched SRCCOPY and colour-keyed copies.
// Use the original source for overlapping blits, including across clip pieces.
#pragma once

static int stretch_pixels(u32 dst, int x, int y, int w, int h, u32 src, int sx, int sy,
                          int sw, int sh, int keyed, u32 key) {
    if (w <= 0 || h <= 0 || sw <= 0 || sh <= 0 ||
        !limited(x) || !limited(y) || !limited(sx) || !limited(sy) ||
        !limited(w) || !limited(h) || !limited(sw) || !limited(sh)) {
        SetLastError(87);
        return 0;
    }
    Context *to_dc = context(dst), *from_dc = context(src);
    if (!to_dc || !from_dc || !device_point(to_dc, &x, &y) || !device_point(from_dc, &sx, &sy)) return 0;
    int dw, dh, iw, ih;
    u32 *to = wxe_dc_pixels(dst, &dw, &dh);
    u32 *from = wxe_dc_pixels(src, &iw, &ih);
    if (!to || !from) return 0;
    u32 *snapshot = NULL;
    if (from == to) {
        snapshot = malloc(iw * ih * 4);
        if (!snapshot) { SetLastError(8); return 0; }
        __builtin_memcpy(snapshot, from, iw * ih * 4);
        from = snapshot;
    }
    u32 kept = copied_bits(to_dc, from_dc);
    ClipWalk walk = {0};
    Rect clip = to_dc->clip;
    int clipped = to_dc->clipped;
    while (clip_next(&to_dc->hole, &clip, &clipped, &walk)) {
        Rect bounds = overlap((Rect){x, y, x + w, y + h}, dc_bounds(to_dc, dw, dh));
        if (clipped) bounds = overlap(bounds, clip);
        for (int j = bounds.top; j < bounds.bottom; ++j) {
            int row = sy + (int)((u32)(j - y) * sh / h);
            if ((u32)row >= (u32)ih) continue;
            unsigned at = 0;
            int start, end;
            while (copy_span(to_dc, j, bounds.left, bounds.right, 0, &at, &start, &end)) {
                for (int i = start; i < end; ++i) {
                    int col = sx + (int)((u32)(i - x) * sw / w);
                    if ((u32)col >= (u32)iw) continue;
                    u32 pixel = from[row * iw + col];
                    if (!keyed || (pixel & 0xffffff) != key) to[j * dw + i] = pixel & kept;
                }
            }
        }
        collect_rect(to_dc, bounds);
    }
    if (snapshot) free(snapshot);
    return finish_blit(to_dc);
}

int WIN(StretchBlt, 44) StretchBlt(u32 dst, int x, int y, int w, int h, u32 src,
                                 int sx, int sy, int sw, int sh, u32 op) {
    if (w == sw && h == sh) return BitBlt(dst, x, y, w, h, src, sx, sy, op);
    if (op != 0xcc0020) return 0;
    return stretch_pixels(dst, x, y, w, h, src, sx, sy, sw, sh, 0, 0);
}

int WIN(TransparentBlt, 44) TransparentBlt(u32 dst, int x, int y, int w, int h, u32 src,
                                         int sx, int sy, int sw, int sh, u32 key) {
    return stretch_pixels(dst, x, y, w, h, src, sx, sy, sw, sh, 1, swap_rb(key));
}
