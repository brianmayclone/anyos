// SPDX-License-Identifier: MIT
// D2D1_PRIMITIVE_BLEND. The source is premultiplied and already scaled by
// the pixel coverage; only COPY needs the coverage (0..255) a second time.
#pragma once
enum { BLEND_OVER, BLEND_COPY, BLEND_MIN, BLEND_ADD, BLEND_MAX, BLEND_MODES };
static Pixel mix(const Target *t, Pixel src, Pixel dst, unsigned coverage) {
    int opaque = t->format.alpha == IGNORE_ALPHA;
    if (t->blend == BLEND_OVER) return over(src, dst, opaque);
    if (opaque) dst |= 0xff000000u;
    unsigned rest = 255 - (src >> 24), keep = 255 - coverage;
    Pixel out = 0;
    for (unsigned shift = 0; shift < 32; shift += 8) {
        unsigned s = src >> shift & 255, d = dst >> shift & 255, v;
        switch (t->blend) {
        case BLEND_COPY: v = s + (d*keep + 127)/255; break;
        case BLEND_MIN: v = s + rest < d ? s + rest : d; break;
        case BLEND_ADD: v = s + d; break;
        default: v = s > d ? s : d; break;
        }
        out |= (v > 255 ? 255 : v) << shift;
    }
    return opaque ? out | 0xff000000u : out;
}
static void set_primitive(Target *t, unsigned blend) {
    LOCK(t->base.owner);
    if (blend >= BLEND_MODES) { fail(t, BAD_ARG); return; }
    if (blend) GFX_COUNT(GS_PRIMITIVE);
    t->blend = blend;
}
static unsigned get_primitive(Target *t) { LOCK(t->base.owner); return t->blend; }
