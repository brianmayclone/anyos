// SPDX-License-Identifier: MIT
// Bitmaps on a graphics object, stretched, turned and with changed colors.
#include "emfplus.h"
#ifdef WXE_EMFPLUS_PLAYBACK
#include "../../arm64/emfplus_play.h"
#endif

typedef struct {
    const Bitmap *image;
    const Adjustment *adjust;
    const ImageAttributes *attributes;
    Matrix back; // from pixel centers of the device to the bitmap
    Span part;
    int samples_x, samples_y, nearest;
} Source;

static u32 pixel(const Source *s, int x, int y) {
    const Bitmap *b = s->image;
    if (x < s->part.l) x = s->part.l;
    if (y < s->part.t) y = s->part.t;
    if (x >= s->part.r) x = s->part.r - 1;
    if (y >= s->part.b) y = s->part.b - 1;
    if (x < 0 || y < 0 || x >= b->width || y >= b->height) {
        const ImageAttributes *a = s->attributes;
        if (!a) return 0;
        if (a->wrap == WRAP_CLAMP) return a->outside;
        x = (int)gp_floor(gp_wrap((float)x + .5f, (float)b->width, a->wrap & WRAP_FLIP_X));
        y = (int)gp_floor(gp_wrap((float)y + .5f, (float)b->height, a->wrap & WRAP_FLIP_Y));
    }
    u32 c = b->pixels[(ptrdiff_t)y * b->pitch + x] | (b->rgb ? 0xff000000u : 0);
    return s->adjust ? gp_adjust(s->adjust, c) : c;
}
// Sums up premultiplied samples, so that transparent pixels contribute
// neither their hidden colors nor dark fringes.
static void add(u32 color, float weight, float *sum) {
    float a = weight * (float)(color >> 24);
    sum[3] += a;
    for (int i = 0; i < 3; ++i) sum[i] += a * (float)(color >> 8 * i & 255);
}
static void between(const Source *s, PointF q, float weight, float *sum) {
    q.x -= .5f, q.y -= .5f;
    float left = gp_floor(q.x), top = gp_floor(q.y), fx = q.x - left, fy = q.y - top;
    int x = (int)left, y = (int)top;
    add(pixel(s, x, y), weight * (1 - fx) * (1 - fy), sum);
    if (fx > 0) add(pixel(s, x + 1, y), weight * fx * (1 - fy), sum);
    if (fy > 0) add(pixel(s, x, y + 1), weight * (1 - fx) * fy, sum);
    if (fx > 0 && fy > 0) add(pixel(s, x + 1, y + 1), weight * fx * fy, sum);
}
static u32 color_at(const void *source, int x, int y) {
    const Source *s = source;
    PointF q = gp_apply(&s->back, (PointF){(float)x + .5f, (float)y + .5f});
    if (!(q.x > -1e8f && q.x < 1e8f && q.y > -1e8f && q.y < 1e8f)) return 0;
    // A hair more keeps places that lie on the edge of a pixel in it.
    if (s->nearest) return pixel(s, (int)gp_floor(q.x + 1e-3f), (int)gp_floor(q.y + 1e-3f));
    float sum[4] = {0, 0, 0, 0}, weight = 1 / (float)(s->samples_x * s->samples_y);
    for (int j = 0; j < s->samples_y; ++j)
        for (int i = 0; i < s->samples_x; ++i) {
            float dx = ((float)i + .5f) / (float)s->samples_x - .5f, dy = ((float)j + .5f) / (float)s->samples_y - .5f;
            const float *m = s->back.m;
            between(s, (PointF){q.x + dx * m[0] + dy * m[2], q.y + dx * m[1] + dy * m[3]}, weight, sum);
        }
    if (!(sum[3] > .5f)) return 0;
    u32 out = (u32)(sum[3] + .5f) << 24;
    for (int i = 0; i < 3; ++i) out |= (u32)(sum[i] / sum[3] + .5f) << 8 * i;
    return out;
}
static int most_samples(float step) {
    if (step < 0) step = -step;
    return step <= 1.01f ? 1 : step >= 8 ? 8 : (int)step + 1;
}
static float near_whole(float v) {
    float n = gp_floor(v + .5f), d = v - n;
    return d < .01f && d > -.01f ? n : v;
}
static int draw(Graphics *g, const Bitmap *b, const PointF *to, RectF from, int unit, const ImageAttributes *attributes) {
    int status = b ? gp_usable(g) : GP_INVALID;
    if (status) return status;
    if (g->target == b || b->locked) return GP_BUSY;
    if (unit != 2 && unit != 0) { // sizes other than pixels
        float k = gp_unit_scale(g, unit);
        from = (RectF){from.x * k, from.y * k, from.w * k, from.h * k};
    }
    if (!from.w || !from.h) return GP_INVALID;
    if (GP_META(g)) return gp_meta_image(g, b, to, from, attributes);
#ifdef WXE_EMFPLUS_PLAYBACK
    if (b->meta && b->meta->type == EMF_PLUS_ONLY) {
        Bitmap *frame = NULL;
        status = plus_frame(b, &frame);
        if (status) return status;
        status = draw(g, frame, to, from, 2, attributes);
        GdipDisposeImage(frame);
        return status;
    }
#endif
    if (!b->pixels) return GP_UNSUPPORTED; // a metafile
    Matrix m = gp_to_device(g), place = gp_from_points(&from, to);
    m = gp_multiply(&place, &m);
    Source s = {.image = b, .adjust = gp_adjustment(attributes), .attributes = attributes, .back = m};
    if (!gp_invert(&s.back)) return GP_OK; // nothing left of it
    s.part = (Span){(int)gp_floor(from.x), (int)gp_floor(from.y), -(int)gp_floor(-from.x - from.w), -(int)gp_floor(-from.y - from.h)};
    const float *v = s.back.m;
    int upright = v[0] > .9999f && v[0] < 1.0001f && v[3] > .9999f && v[3] < 1.0001f && v[1] == 0 && v[2] == 0;
    s.nearest = g->state.interpolation == 5 || (upright && near_whole(v[4]) == gp_floor(near_whole(v[4])) && near_whole(v[5]) == gp_floor(near_whole(v[5])));
    s.samples_x = most_samples(v[0]) > most_samples(v[1]) ? most_samples(v[0]) : most_samples(v[1]);
    s.samples_y = most_samples(v[3]) > most_samples(v[2]) ? most_samples(v[3]) : most_samples(v[2]);
    Path box;
    gp_path_init(&box, FILL_ALTERNATE);
    status = gp_path_rect(&box, from);
    gp_path_transform(&box, &m);
    for (int i = 0; i < box.count; ++i) box.points[i] = (PointF){near_whole(box.points[i].x), near_whole(box.points[i].y)};
    int kept = g->state.smoothing;
    // Upright pictures fill whole pixels, only turned ones get smooth edges.
    if (m.m[1] == 0 && m.m[2] == 0) g->state.smoothing = 3;
    if (!status) status = gp_draw_shape(g, &box, color_at, &s);
    g->state.smoothing = kept;
    gp_path_free(&box);
    return status;
}
static int draw_rect(Graphics *g, const Bitmap *b, RectF to, RectF from, int unit, const ImageAttributes *a) {
    if (!to.w || !to.h) return b ? gp_usable(g) : GP_INVALID;
    PointF p[3] = {{to.x, to.y}, {to.x + to.w, to.y}, {to.x, to.y + to.h}};
    return draw(g, b, p, from, unit, a);
}
static RectF all(const Bitmap *b) { return b ? (RectF){0, 0, (float)b->width, (float)b->height} : (RectF){0, 0, 1, 1}; }

int WIN(GdipDrawImageRect, 24) GdipDrawImageRect(Graphics *g, const Bitmap *b, float x, float y, float w, float h) {
    return draw_rect(g, b, (RectF){x, y, w, h}, all(b), 2, NULL);
}
int WIN(GdipDrawImageRectI, 24) GdipDrawImageRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h) {
    return GdipDrawImageRect(g, b, (float)x, (float)y, (float)w, (float)h);
}
int WIN(GdipDrawImage, 16) GdipDrawImage(Graphics *g, const Bitmap *b, float x, float y) {
    RectF r = all(b);
    return GdipDrawImageRect(g, b, x, y, r.w, r.h);
}
int WIN(GdipDrawImageI, 16) GdipDrawImageI(Graphics *g, const Bitmap *b, int x, int y) { return GdipDrawImage(g, b, (float)x, (float)y); }
int WIN(GdipDrawImagePointRect, 36)
GdipDrawImagePointRect(Graphics *g, const Bitmap *b, float x, float y, float sx, float sy, float sw, float sh, int unit) {
    float k = g && unit != 2 ? gp_unit_scale(g, unit) : 1;
    return draw_rect(g, b, (RectF){x, y, sw * k, sh * k}, (RectF){sx, sy, sw, sh}, unit, NULL);
}
int WIN(GdipDrawImagePointRectI, 36)
GdipDrawImagePointRectI(Graphics *g, const Bitmap *b, int x, int y, int sx, int sy, int sw, int sh, int unit) {
    return GdipDrawImagePointRect(g, b, (float)x, (float)y, (float)sx, (float)sy, (float)sw, (float)sh, unit);
}
// Drawing is quick, so nobody is asked whether to stop.
int WIN(GdipDrawImageRectRect, 56)
GdipDrawImageRectRect(Graphics *g, const Bitmap *b, float x, float y, float w, float h, float sx, float sy, float sw, float sh, int unit,
                      const ImageAttributes *a, void *abort_fn, void *data) {
    (void)abort_fn, (void)data;
    return draw_rect(g, b, (RectF){x, y, w, h}, (RectF){sx, sy, sw, sh}, unit, a);
}
int WIN(GdipDrawImageRectRectI, 56)
GdipDrawImageRectRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h, int sx, int sy, int sw, int sh, int unit,
                       const ImageAttributes *a, void *abort_fn, void *data) {
    return GdipDrawImageRectRect(g, b, (float)x, (float)y, (float)w, (float)h, (float)sx, (float)sy, (float)sw, (float)sh, unit, a, abort_fn, data);
}
int WIN(GdipDrawImagePointsRect, 48)
GdipDrawImagePointsRect(Graphics *g, const Bitmap *b, const PointF *p, int count, float sx, float sy, float sw, float sh, int unit,
                        const ImageAttributes *a, void *abort_fn, void *data) {
    (void)abort_fn, (void)data;
    if (!p || count != 3) return p && count == 4 ? GP_UNSUPPORTED : GP_INVALID;
    return draw(g, b, p, (RectF){sx, sy, sw, sh}, unit, a);
}
int WIN(GdipDrawImagePointsRectI, 48)
GdipDrawImagePointsRectI(Graphics *g, const Bitmap *b, const PointI *p, int count, int sx, int sy, int sw, int sh, int unit,
                         const ImageAttributes *a, void *abort_fn, void *data) {
    if (!p || count != 3) return p && count == 4 ? GP_UNSUPPORTED : GP_INVALID;
    PointF f[3];
    for (int i = 0; i < 3; ++i) f[i] = (PointF){(float)p[i].x, (float)p[i].y};
    return GdipDrawImagePointsRect(g, b, f, 3, (float)sx, (float)sy, (float)sw, (float)sh, unit, a, abort_fn, data);
}
int WIN(GdipDrawImagePoints, 16) GdipDrawImagePoints(Graphics *g, const Bitmap *b, const PointF *p, int count) {
    RectF r = all(b);
    return GdipDrawImagePointsRect(g, b, p, count, r.x, r.y, r.w, r.h, 2, NULL, NULL, NULL);
}
int WIN(GdipDrawImagePointsI, 16) GdipDrawImagePointsI(Graphics *g, const Bitmap *b, const PointI *p, int count) {
    RectF r = all(b);
    return GdipDrawImagePointsRectI(g, b, p, count, 0, 0, (int)r.w, (int)r.h, 2, NULL, NULL, NULL);
}

// Textures
static int texture(const Bitmap *b, RectF r, int wrap, const ImageAttributes *a, Brush **out) {
    if (!b || !b->pixels || b->locked) return b && b->pixels ? GP_BUSY : GP_INVALID;
    int x = (int)r.x, y = (int)r.y, w = (int)r.w, h = (int)r.h;
    if (x < 0 || y < 0 || w <= 0 || h <= 0 || x > b->width - w || y > b->height - h) return GP_INVALID;
    int status = gp_texture(b->pixels + (ptrdiff_t)y * b->pitch + x, w, h, b->pitch, b->rgb, wrap, out);
    const Adjustment *adj = gp_adjustment(a);
    for (int i = 0; i < w * h && !status && adj; ++i) (*out)->pixels[i] = gp_adjust(adj, (*out)->pixels[i]);
    return status;
}
int WIN(GdipCreateTexture, 12) GdipCreateTexture(const Bitmap *b, int wrap, Brush **out) { return texture(b, all(b), wrap, NULL, out); }
int WIN(GdipCreateTexture2, 28) GdipCreateTexture2(const Bitmap *b, int wrap, float x, float y, float w, float h, Brush **out) {
    return texture(b, (RectF){x, y, w, h}, wrap, NULL, out);
}
int WIN(GdipCreateTexture2I, 28) GdipCreateTexture2I(const Bitmap *b, int wrap, int x, int y, int w, int h, Brush **out) {
    return texture(b, (RectF){(float)x, (float)y, (float)w, (float)h}, wrap, NULL, out);
}
int WIN(GdipCreateTextureIA, 28)
GdipCreateTextureIA(const Bitmap *b, const ImageAttributes *a, float x, float y, float w, float h, Brush **out) {
    return texture(b, (RectF){x, y, w, h}, a ? a->wrap : WRAP_TILE, a, out);
}
int WIN(GdipCreateTextureIAI, 28)
GdipCreateTextureIAI(const Bitmap *b, const ImageAttributes *a, int x, int y, int w, int h, Brush **out) {
    return GdipCreateTextureIA(b, a, (float)x, (float)y, (float)w, (float)h, out);
}
int WIN(GdipGetTextureImage, 8) GdipGetTextureImage(const Brush *t, Bitmap **out) {
    if (!t || !out || t->kind != BRUSH_TEXTURE) return GP_INVALID;
    Bitmap view = {.width = t->width, .height = t->height, .pitch = t->width, .pixels = t->pixels};
    return GdipCloneImage(&view, out);
}
