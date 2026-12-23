// SPDX-License-Identifier: MIT
// IWICBitmapScaler, IWICFormatConverter and IWICBitmapClipper. A stage reads
// its source for each CopyPixels call and only the rows that it needs, so
// stages can be chained without intermediate copies of the whole image.
enum { NOT_READY = 0x88982f0cu, WRONG_STATE = 0x88982f04u };
enum { NEAREST, LINEAR, CUBIC, FANT, SMOOTH_CUBIC };
typedef struct {
    Object base;
    Object *source;
    Guid format;            // of the result
    Layout from, to;
    unsigned width, height; // of the source
    unsigned mode;
    Rect area;              // the result, x and y only for the clipper
} Stage;
static const void *const scaler_methods[9], *const converter_methods[10], *const clipper_methods[9];

static int stage_id(Object *o, const Guid *id) {
    static const Guid clip = {0xe4fbcf03,0x223d,0x4e81,{0x93,0x33,0xd6,0x35,0x55,0x6d,0xd1,0xb5}};
    if (o->v != scaler_methods && o->v != converter_methods && o->v != clipper_methods) return 0;
    return wic_id(id, 0x120) || (o->v == scaler_methods && wic_id(id, 0x302)) ||
        (o->v == converter_methods && wic_id(id, 0x301)) || (o->v == clipper_methods && same(id, &clip));
}
static void stage_close(Object *o) {
    if (o->v != scaler_methods && o->v != converter_methods && o->v != clipper_methods) return;
    Object *source = ((Stage *)o)->source;
    if (source) ((unsigned (*)(Object *))source->v[2])(source);
}
static Hr stage(const void *const *methods, Stage **out) {
    if (!out) return POINTER;
    *out = create(methods, sizeof **out);
    return *out ? 0 : MEMORY;
}
static Hr scaler(Object *f, Stage **out) { (void)f; return stage(scaler_methods, out); }
static Hr converter(Object *f, Stage **out) { (void)f; return stage(converter_methods, out); }
static Hr clipper(Object *f, Stage **out) { (void)f; return stage(clipper_methods, out); }

// Checks the source. The caller takes a reference with stage_attach.
static Hr stage_source(Stage *s, Object *source) {
    if (!source) return INVALID;
    if (s->source) return WRONG_STATE;
    Hr hr = CALL(source,3,unsigned *,unsigned *)(source,&s->width,&s->height);
    if (!hr) hr = CALL(source,4,Guid *)(source,&s->format);
    if (hr) return hr;
    s->from = s->to = layout(&s->format);
    if (!s->from.size) return FORMAT;
    if (!s->width || !s->height || s->width > MAX_BYTES / 4 || s->height > MAX_BYTES / 4) return INVALID;
    s->area = (Rect){0, 0, (int)s->width, (int)s->height};
    return 0;
}
static Hr stage_attach(Stage *s, Object *source) {
    ((unsigned (*)(Object *))source->v[1])(source);
    s->source = source;
    return 0;
}
static Hr scaler_open(Stage *s, Object *source, unsigned w, unsigned h, unsigned mode) {
    if (!w || !h || w > MAX_BYTES / 4 || h > MAX_BYTES / 4 || mode > SMOOTH_CUBIC) return INVALID;
    Hr hr = stage_source(s, source);
    if (hr) return hr;
    s->area = (Rect){0, 0, (int)w, (int)h};
    s->mode = mode;
    return stage_attach(s, source);
}
static Hr converter_open(Stage *s, Object *source, const Guid *dest, unsigned dither, Object *colors,
                         double threshold, unsigned translate) {
    (void)dither; (void)colors; (void)threshold; (void)translate; // only for formats with a palette
    if (!dest) return INVALID;
    Layout to = layout(dest);
    if (!to.size) return FORMAT;
    Hr hr = stage_source(s, source);
    if (hr) return hr;
    s->format = *dest;
    s->to = to;
    return stage_attach(s, source);
}
static Hr converter_can(Stage *s, const Guid *source, const Guid *dest, int *out) {
    (void)s;
    if (!source || !dest || !out) return INVALID;
    *out = pixel_size(source) && pixel_size(dest);
    return 0;
}
static Hr clipper_open(Stage *s, Object *source, const Rect *r) {
    if (!r) return INVALID;
    Hr hr = stage_source(s, source);
    if (hr) return hr;
    if (r->x < 0 || r->y < 0 || r->w < 1 || r->h < 1 || (unsigned)r->x + (unsigned)r->w > s->width ||
        (unsigned)r->y + (unsigned)r->h > s->height) return INVALID;
    s->area = *r;
    return stage_attach(s, source);
}

static Hr stage_size(Stage *s, unsigned *w, unsigned *h) {
    if (!w || !h) return POINTER;
    if (!s->source) return NOT_READY;
    *w = s->area.w;
    *h = s->area.h;
    return 0;
}
static Hr stage_format(Stage *s, Guid *id) {
    if (!id) return POINTER;
    if (!s->source) return NOT_READY;
    *id = s->format;
    return 0;
}
static Hr stage_dpi(Stage *s, double *x, double *y) {
    return s->source ? CALL(s->source,5,double *,double *)(s->source,x,y) : NOT_READY;
}
static Hr stage_read(Stage *s, Rect r, unsigned stride, uint8_t *out) {
    return CALL(s->source,7,const Rect *,unsigned,unsigned,uint8_t *)(
        s->source, &r, stride, stride*(r.h-1) + r.w*s->from.size, out);
}
// The requested part of the result, after all checks of CopyPixels.
static Hr stage_region(Stage *s, const Rect *r, unsigned stride, unsigned cap, const uint8_t *dst, Rect *out) {
    if (!s->source) return NOT_READY;
    *out = r ? *r : (Rect){0, 0, s->area.w, s->area.h};
    if (!dst || out->x < 0 || out->y < 0 || out->w < 1 || out->h < 1 ||
        (unsigned)out->x + (unsigned)out->w > (unsigned)s->area.w ||
        (unsigned)out->y + (unsigned)out->h > (unsigned)s->area.h) return INVALID;
    unsigned row = out->w * s->to.size;
    if (stride < row) return INVALID;
    return (uint64_t)stride*(out->h-1) + row > cap ? SMALL : 0;
}
static Hr clipper_copy(Stage *s, const Rect *rect, unsigned stride, unsigned cap, uint8_t *dst) {
    Rect r;
    Hr hr = stage_region(s, rect, stride, cap, dst, &r);
    if (hr) return hr;
    r.x += s->area.x;
    r.y += s->area.y;
    return stage_read(s, r, stride, dst);
}
static Hr converter_copy(Stage *s, const Rect *rect, unsigned stride, unsigned cap, uint8_t *dst) {
    Rect r;
    Hr hr = stage_region(s, rect, stride, cap, dst, &r);
    if (hr) return hr;
    uint8_t *row = HeapAlloc(GetProcessHeap(), 0, (size_t)r.w * s->from.size);
    if (!row) return MEMORY;
    for (int y = 0; y < r.h && !hr; ++y) {
        hr = stage_read(s, (Rect){r.x, r.y + y, r.w, 1}, r.w * s->from.size, row);
        if (!hr) convert_row(s->from, s->to, row, dst + (size_t)y*stride, r.w);
    }
    HeapFree(GetProcessHeap(), 0, row);
    return hr;
}

// How far a filter reaches from the center of a target pixel, in pixels of
// the source, and the weight of source pixel i for target pixel d.
static double scale_reach(unsigned mode, double ratio) {
    double wide = ratio > 1 ? ratio : 1;
    return mode == FANT ? wide / 2 + 1 : mode == CUBIC ? 2 : mode == SMOOTH_CUBIC ? 2 * wide : 1;
}
static double scale_weight(unsigned mode, double ratio, int d, int i) {
    double center = (d + .5) * ratio, t = i + .5 - center;
    if (mode == NEAREST) return i == (int)center;
    if (mode == FANT && ratio > 1) { // the covered area
        double l = d * ratio, r = l + ratio;
        if (l < i) l = i;
        if (r > i + 1) r = i + 1;
        return r > l ? r - l : 0;
    }
    if (t < 0) t = -t;
    if (mode == LINEAR || mode == FANT) return t < 1 ? 1 - t : 0;
    if (mode == SMOOTH_CUBIC && ratio > 1) t /= ratio;
    return t < 1 ? (1.5*t - 2.5)*t*t + 1 : t < 2 ? ((-.5*t + 2.5)*t - 4)*t + 2 : 0;
}
static int scale_first(unsigned mode, double ratio, int d, int limit) {
    double at = (d + .5) * ratio - scale_reach(mode, ratio);
    return at <= 0 ? 0 : at >= limit ? limit - 1 : (int)at;
}
static int scale_last(unsigned mode, double ratio, int d, int limit) {
    double at = (d + .5) * ratio + scale_reach(mode, ratio);
    return at >= limit - 1 ? limit - 1 : (int)at;
}
// Filters one source row to the requested columns, premultiplied.
static void scale_row(const Stage *s, double ratio, Rect r, const uint8_t *row, float *out) {
    unsigned size = s->from.size;
    for (int x = 0; x < r.w; ++x, out += 4) {
        double sum[4] = {0}, total = 0;
        int last = scale_last(s->mode, ratio, r.x + x, s->width);
        for (int i = scale_first(s->mode, ratio, r.x + x, s->width); i <= last; ++i) {
            double w = scale_weight(s->mode, ratio, r.x + x, i);
            if (w == 0) continue;
            const uint8_t *p = row + (size_t)i * size;
            double a = s->from.alpha ? p[3] : 255, c = s->from.alpha == 1 ? w * a / 255 : w;
            for (unsigned k = 0; k < 3; ++k) sum[k] += c * p[k];
            sum[3] += w * a;
            total += w;
        }
        for (unsigned k = 0; k < 4; ++k) out[k] = total ? (float)(sum[k] / total) : 0;
    }
}
static uint8_t scale_byte(double v, double limit) {
    return (uint8_t)((v < 0 ? 0 : v > limit ? limit : v) + .5);
}
static Hr scaler_copy(Stage *s, const Rect *rect, unsigned stride, unsigned cap, uint8_t *dst) {
    Rect r;
    Hr hr = stage_region(s, rect, stride, cap, dst, &r);
    if (hr) return hr;
    double rx = (double)s->width / s->area.w, ry = (double)s->height / s->area.h;
    unsigned size = s->from.size, bytes = s->width * size;
    // A source row, its filtered pixels and the sum of a target row.
    size_t line = (size_t)r.w * 4;
    float *scaled = HeapAlloc(GetProcessHeap(), 0, line * 4 * sizeof *scaled + bytes);
    if (!scaled) return MEMORY;
    float *sum = scaled + line * 3;
    uint8_t *row = (uint8_t *)(sum + line);
    // Neighboring target rows share up to three filtered source rows.
    int cached[3] = {-1, -1, -1};
    for (int y = 0; y < r.h && !hr; ++y) {
        float total = 0;
        for (size_t i = 0; i < line; ++i) sum[i] = 0;
        int last = scale_last(s->mode, ry, r.y + y, s->height);
        for (int i = scale_first(s->mode, ry, r.y + y, s->height); i <= last; ++i) {
            float w = (float)scale_weight(s->mode, ry, r.y + y, i);
            if (w == 0) continue;
            unsigned slot = (unsigned)i % 3;
            float *from = scaled + line * slot;
            if (cached[slot] != i) {
                hr = stage_read(s, (Rect){0, i, (int)s->width, 1}, bytes, row);
                if (hr) break;
                scale_row(s, rx, r, row, from);
                cached[slot] = i;
            }
            for (size_t k = 0; k < line; ++k) sum[k] += w * from[k];
            total += w;
        }
        uint8_t *q = dst + (size_t)y * stride;
        for (int x = 0; x < r.w && !hr; ++x, q += size) {
            const float *p = sum + (size_t)x * 4;
            uint8_t a = scale_byte(p[3] / total, 255);
            for (unsigned k = 0; k < 3; ++k) {
                double v = p[k] / total;
                if (s->to.alpha == 1) v = p[3] > 0 ? v * 255 * total / p[3] : 0;
                q[k] = scale_byte(v, s->to.alpha == 2 ? a : 255);
            }
            if (size == 4) q[3] = a;
        }
    }
    HeapFree(GetProcessHeap(), 0, scaled);
    return hr;
}
#define STAGE(copy) query, retain, release, stage_size, stage_format, stage_dpi, palette, copy
static const void *const scaler_methods[] = {STAGE(scaler_copy), scaler_open};
static const void *const converter_methods[] = {STAGE(converter_copy), converter_open, converter_can};
static const void *const clipper_methods[] = {STAGE(clipper_copy), clipper_open};
#undef STAGE
