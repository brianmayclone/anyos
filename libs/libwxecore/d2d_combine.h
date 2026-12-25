// SPDX-License-Identifier: MIT
// Effects of the application whose transform graph is one blend transform.
// The first input is copied, each further input is blended on top of it.
#pragma once

static float blend_factor(unsigned kind, const float *src, const float *dst, unsigned c, const float *constant) {
    float a = src[3], b = dst[3];
    switch (kind) {
    case 1: return 0;
    case 2: return 1;
    case 3: return src[c];
    case 4: return 1 - src[c];
    case 5: return a;
    case 6: return 1 - a;
    case 7: return b;
    case 8: return 1 - b;
    case 9: return dst[c];
    case 10: return 1 - dst[c];
    case 11: return c == 3 ? 1 : lower(a, 1 - b);
    case 14: return constant[c];
    case 15: return 1 - constant[c];
    default: return 0;
    }
}
static int blend_known(const FxBlendDesc *d) {
    const unsigned kinds[] = {d->src, d->dst, d->src_alpha, d->dst_alpha};
    for (unsigned i = 0; i < 4; ++i)
        if (!kinds[i] || kinds[i] > 15 || kinds[i] == 12 || kinds[i] == 13) return 0;
    return d->op - 1 < 5 && d->op_alpha - 1 < 5;
}
static Pixel blend_pixel(const FxBlendDesc *d, Pixel src, Pixel dst) {
    // Channels in the order of the blend factor: red, green, blue, alpha.
    static const unsigned shift[] = {16, 8, 0, 24};
    float s[4], t[4];
    for (unsigned c = 0; c < 4; ++c) {
        s[c] = (src >> shift[c] & 255) / 255.f;
        t[c] = (dst >> shift[c] & 255) / 255.f;
    }
    Pixel out = 0;
    for (unsigned c = 0; c < 4; ++c) {
        unsigned op = c == 3 ? d->op_alpha : d->op;
        float a = s[c] * blend_factor(c == 3 ? d->src_alpha : d->src, s, t, c, d->factor);
        float b = t[c] * blend_factor(c == 3 ? d->dst_alpha : d->dst, s, t, c, d->factor);
        float v = op == 1 ? a + b : op == 2 ? a - b : op == 3 ? b - a :
            op == 4 ? lower(s[c], t[c]) : upper(s[c], t[c]);
        out |= (Pixel)(unit(v) * 255 + .5f) << shift[c];
    }
    return out;
}

static Hr resolve_blend(Target *t, Effect *fx, const BlendNode *node, int draw, unsigned depth, ResolvedImage *result) {
    FxBlendDesc desc = node->desc;
    if (!blend_known(&desc)) return UNSUPPORTED;
    ResolvedImage *in = HeapAlloc(GetProcessHeap(), 8, fx->input_count * sizeof *in);
    if (!in) return NO_MEMORY;
    Hr hr = 0;
    unsigned count = 0;
    Box box = {0};
    for (; !hr && count < fx->input_count; ++count) {
        hr = resolve_image(t, (Target *)fx->inputs[count], NULL, 1, draw, depth + 1, in + count);
        if (hr) break;
        Box b = in[count].output;
        if (!count) box = b;
        else box = (Box){lower(box.l, b.l), lower(box.t, b.t), upper(box.r, b.r), upper(box.b, b.b)};
    }
    Point dpi = drawing_dpi(t);
    float sx = dpi.x/96, sy = dpi.y/96, w = (box.r - box.l)*sx, h = (box.b - box.t)*sy;
    *result = (ResolvedImage){.dpi = dpi, .base = box, .linear = 1};
    if (!hr && !(w >= 0 && h >= 0 && w <= MAX_EDGE && h <= MAX_EDGE)) hr = UNSUPPORTED;
    if (!hr) result->size = (Size){(unsigned)w + (w > (unsigned)w), (unsigned)h + (h > (unsigned)h)};
    if (!hr && draw && result->size.w && result->size.h) {
        result->memory = HeapAlloc(GetProcessHeap(), 8, (size_t)result->size.w * result->size.h * sizeof(Pixel));
        if (!result->memory) hr = NO_MEMORY;
        for (unsigned i = 0; !hr && i < count; ++i) {
            // One bitmap may be several inputs, so map one after the other.
            hr = image_map(in + i);
            if (hr) break;
            for (unsigned y = 0; y < result->size.h; ++y)
                for (unsigned x = 0; x < result->size.w; ++x) {
                    Pixel *out = result->memory + (size_t)y * result->size.w + x, p = 0;
                    if (!image_at(in + i, box.l + (x + .5f)/sx, box.t + (y + .5f)/sy, &p)) p = 0;
                    *out = i ? blend_pixel(&desc, p, *out) : p;
                }
            hr = image_unmap(in + i);
        }
    }
    for (unsigned i = 0; i < count; ++i) image_free(in + i);
    HeapFree(GetProcessHeap(), 0, in);
    if (hr) image_free(result);
    return hr;
}

// Effects are told about changed properties before they are drawn. They may
// then replace their graph, so the callback runs without the factory lock.
static Effect *changed_effect(Surface *image, unsigned depth) {
    if (!image || image->methods != output_methods || depth > MAX_EFFECT_DEPTH) return NULL;
    Effect *fx = image_effect(image);
    if (fx->impl && fx->changed) return fx;
    for (unsigned i = 0; i < fx->input_count; ++i) {
        Effect *found = changed_effect(fx->inputs[i], depth + 1);
        if (found) return found;
    }
    return NULL;
}
static Hr prepare_effects(Target *t, Target *image) {
    for (unsigned round = 0; round < 256; ++round) {
        Effect *fx;
        {
            LOCK(t->base.owner);
            fx = changed_effect((Surface *)image, 0);
            if (!fx) return 0;
            fx->changed = 0;
            retain(&fx->base);
        }
        Hr hr = SURFACE_FN(fx->impl,4,unsigned)(fx->impl, 1); // D2D1_CHANGE_TYPE_PROPERTIES
        fx_release(fx);
        if (hr & 0x80000000u) return hr;
    }
    return UNSUPPORTED;
}
