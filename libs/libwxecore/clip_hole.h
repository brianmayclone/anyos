// SPDX-License-Identifier: MIT
// ExcludeClipRect with a piece inside of the clip. The clip stays one
// rectangle, and the piece is a hole in it that fills leave out: they run
// once for every part around it. Shared by gdi.c of both widths, which have
// Rect, max_i and min_i. All coordinates are device pixels.
typedef struct { Rect cut; int set; } ClipHole;
typedef struct { Rect clip; int clipped, at; } ClipWalk;

// Scaling can reuse source pixels after a write in either direction.
// Pack just the requested 32-bit rectangle in its original row order.
static void snapshot_dib_rect(unsigned char *dst, const unsigned char *src,
                              int stride, int x, int y, int width, int height) {
    for (int i = 0; i < height; ++i)
        __builtin_memcpy(dst + i * width * 4, src + (y + i) * stride + x * 4, width * 4);
}

// A packed 32-bit DIB can supply its own source pixels. Move the far
// span first when a rightward copy overlaps the source across the cut.
static void copy_dib_row(const ClipHole *hole, int y, int left, int right,
                         unsigned *dst, const unsigned char *src) {
    if (!hole->set || y < hole->cut.top || y >= hole->cut.bottom ||
        right <= hole->cut.left || left >= hole->cut.right) {
        __builtin_memmove(dst, src, (right - left) * 4);
        return;
    }
    int first = max_i(0, hole->cut.left - left);
    int last = min_i(right, hole->cut.right) - left;
    int backward = (uintptr_t)dst > (uintptr_t)src;
    if (!backward && first) __builtin_memmove(dst, src, first * 4);
    if (left + last < right)
        __builtin_memmove(dst + last, src + last * 4, (right - left - last) * 4);
    if (backward && first) __builtin_memmove(dst, src, first * 4);
}

// Both the intersected bounds and the saved exclusion are in device pixels.
static int clip_contains(Rect bounds, const ClipHole *hole, int x, int y) {
    return point_in_parts(&bounds, 1, x, y) &&
           (!hole->set || !point_in_parts(&hole->cut, 1, x, y));
}

// The query is already intersected with the bounding clip. Any nonempty
// piece outside the exclusion is enough, even if the others are hidden.
static int clip_visible(Rect query, const ClipHole *hole, const Rect *parts, unsigned count) {
    for (unsigned i = 0; i < (count ? count : 1); ++i) {
        Rect r = query;
        if (count) {
            r.left = max_i(r.left, parts[i].left);
            r.top = max_i(r.top, parts[i].top);
            r.right = min_i(r.right, parts[i].right);
            r.bottom = min_i(r.bottom, parts[i].bottom);
        }
        if (r.left >= r.right || r.top >= r.bottom) continue;
        if (!hole->set || r.left < hole->cut.left || r.top < hole->cut.top ||
            r.right > hole->cut.right || r.bottom > hole->cut.bottom) return 1;
    }
    return 0;
}

// Goes through the parts above, below, left and right of the hole. While it
// returns true, CLIP is the current part. At the end CLIP is as before.
static int clip_next(const ClipHole *hole, Rect *clip, int *clipped, ClipWalk *walk) {
    enum { FAR_AWAY = 1 << 28 };
    if (!hole->set) return walk->at++ == 0;
    if (!walk->at) walk->clip = *clip, walk->clipped = *clipped;
    if (walk->at == 4) {
        *clip = walk->clip, *clipped = walk->clipped;
        return 0;
    }
    Rect part = walk->clipped ? walk->clip : (Rect){-FAR_AWAY, -FAR_AWAY, FAR_AWAY, FAR_AWAY};
    const Rect cut = hole->cut;
    if (walk->at == 0) part.bottom = min_i(part.bottom, cut.top);
    else if (walk->at == 1) part.top = max_i(part.top, cut.bottom);
    else {
        part.top = max_i(part.top, cut.top), part.bottom = min_i(part.bottom, cut.bottom);
        if (walk->at == 2) part.right = min_i(part.right, cut.left);
        else part.left = max_i(part.left, cut.right);
    }
    *clip = part.left < part.right && part.top < part.bottom ? part : (Rect){0};
    *clipped = 1;
    ++walk->at;
    return 1;
}

// Split only the device clip. Each piece sees the same start and endpoint,
// so the pen pattern advances across the cut and wide stamps stay clipped.
static void stroke_clipped(Image *im, Rect clip, const ClipHole *hole, Point a, Point b,
                           int style, int width, Color color, int rop, const Rect *parts, unsigned count) {
    ClipWalk walk = {0};
    int clipped = 1;
    while (clip_next(hole, &clip, &clipped, &walk)) {
        if (clip.left >= clip.right || clip.top >= clip.bottom) continue;
        raster_stroke_parts(im, clip, a, b, style, width, color, rop, parts, count);
    }
}

// Keep the focus outline on the original edges when splitting the clip.
static void focus_clipped(Image *im, Rect box, Rect clip, const ClipHole *hole,
                          const Rect *parts, unsigned count) {
    ClipWalk walk = {0};
    int clipped = 1;
    while (clip_next(hole, &clip, &clipped, &walk))
        raster_focus(im, box, clip, parts, count);
}
