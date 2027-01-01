// SPDX-License-Identifier: MIT
// DRAW_TEXT returns one byte per pixel, in bands no larger than the UI
// transport. The host never sees a PE pixel pointer or the selected DC.
typedef struct {
    u32 flags, size, width, height, top, rows;
    uintptr_t mask;
    u32 measured, extent, bottom;
} TextRequest;
_Static_assert(offsetof(TextRequest, measured) == 24 + sizeof(uintptr_t), "WXE draw text request");

static u32 blend_text(u32 dst, u32 src, u32 coverage) {
    if (coverage == 1)
        return dst;
    if (coverage == 255)
        return src;
    u32 color = src & 0xff000000;
    for (unsigned shift = 0; shift <= 16; shift += 8) {
        u32 value = ((src >> shift) & 255) * coverage + ((dst >> shift) & 255) * (255 - coverage);
        color |= ((value + 127) / 255) << shift;
    }
    return color;
}

enum { TEXT_SIDE = 8192 };

// A text without a character is as high as a line, and DT_CALCRECT leaves
// nothing of the width. 0 if there are characters.
static int draw_nothing(const u16 *s, int n, Rect *r, u32 flags, int height) {
    if (!s || !r || n < -1 || n > 0 || (n && *s)) return 0;
    if (flags & 0x400) {
        r->right = r->left;
        r->bottom = r->top + (flags & 0x20 ? height : 0);
    }
    return height;
}

static int draw_wide(uintptr_t surface, const u16 *s, int n, Rect *r, u32 flags, int size,
                     u32 *pixels, int width, int height, int pitch, u32 fg, u32 bg, int opaque, Rect clip) {
    Rect *const caller = r;
    Rect near;
    if (r) {
        near = (Rect){r->left, r->top, far_edge(r->right), far_edge(r->bottom)};
        r = &near;
    }
    if (!s || !r || n < -1 || n > 4096 || !limited(r->left) || !limited(r->right) ||
        !limited(r->top) || !limited(r->bottom)) {
        SetLastError(87);
        return 0;
    }
    if (n == -1) {
        for (n = 0; n <= 4096 && s[n]; ++n) {}
        if (n > 4096) {
            SetLastError(87);
            return 0;
        }
    }
    int w = max_i(0, r->right - r->left), h = max_i(0, r->bottom - r->top);
    // Programs also pass 10000 for "as much as it takes". Where the text does
    // not lean on the far edge, a shorter one gives the same.
    if (flags & 0x400 || !(flags & 3)) w = min_i(w, TEXT_SIDE);
    if (flags & 0x400 || !(flags & 12)) h = min_i(h, TEXT_SIDE);
    if (!n || w > TEXT_SIDE || h > TEXT_SIDE)
        return 0;
    TextRequest req = {.flags = flags, .size = size, .width = w, .height = h};
    if (flags & 0x400) {
        if (!request_text(surface, s, n, &req))
            return 0;
        caller->right = r->left + req.measured;
        caller->bottom = r->top + req.extent;
        return req.extent;
    }
    if (!pixels)
        return 0;
    // DT_NOCLIP uses the rectangle for wrapping and alignment only. A
    // zero-height rectangle can still anchor several lines of visible ink.
    // Measure with the original constraints before allocating mask bands.
    Rect bounds;
    int dy = 0;
    if (flags & 0x100) {
        TextRequest measure = req;
        measure.flags |= 0x400;
        if (!request_text(surface, s, n, &measure) || measure.extent > 8192 ||
            measure.measured > 8192)
            return 0;
        bounds = *r;
        if ((int)measure.measured > w) {
            int extra = w - (int)measure.measured;
            bounds.left += flags & 2 ? extra : flags & 1 ? extra / 2 : 0;
            req.width = w = measure.measured;
        }
        if (flags & 0x20) {
            int extra = h - (int)measure.extent;
            dy = flags & 8 ? extra : flags & 4 ? extra / 2 : 0;
            bounds.top += dy;
        }
        req.height = h = measure.extent;
        r = &bounds;
    }
    if (!w || !h)
        return 0;
    int rows = min_i(65536 / w, h);
    u8 *mask = malloc(rows * w);
    if (!mask) {
        SetLastError(8);
        return 0;
    }
    req.mask = (uintptr_t)mask;
    int left = max_i(0, max_i(0, clip.left) - r->left);
    int right = min_i(w, min_i(width, clip.right) - r->left);
    for (int top = 0; top < h; top += rows) {
        req.top = top;
        req.rows = min_i(rows, h - top);
        if (!request_text(surface, s, n, &req)) {
            free(mask);
            return 0;
        }
        for (int y = 0; y < (int)req.rows; ++y) {
            int py = r->top + top + y;
            if (py < 0 || py >= height || py < clip.top || py >= clip.bottom)
                continue;
            for (int x = left; x < right; ++x) {
                unsigned a = mask[y * w + x];
                if (a) {
                    u32 *out = pixels + (py * pitch + r->left + x);
                    *out = blend_text(opaque ? bg : *out, fg, a);
                }
            }
        }
        if (top + rows >= (int)req.bottom)
            break;
    }
    free(mask);
    return max_i(0, (int)req.bottom + dy);
}
