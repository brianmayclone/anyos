// SPDX-License-Identifier: MIT
// ExcludeClipRect with a piece inside of the clip. The clip stays one
// rectangle, and the piece is a hole in it that fills leave out: they run
// once for every part around it. Shared by gdi.c of both widths, which have
// Rect, max_i and min_i. All coordinates are device pixels.
typedef struct { Rect cut; int set; } ClipHole;
typedef struct { Rect clip; int clipped, at; } ClipWalk;

// Region rectangles are in device coordinates with exclusive right and bottom edges.
static int point_in_parts(const Rect *parts, unsigned count, int x, int y) {
    for (unsigned i = 0; i < count; ++i) {
        const Rect *r = &parts[i];
        if (r->left <= x && x < r->right && r->top <= y && y < r->bottom) return 1;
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
