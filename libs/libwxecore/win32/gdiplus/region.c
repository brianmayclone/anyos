// SPDX-License-Identifier: MIT
// Regions as trees of rectangles, paths and operations. Pixels are only
// computed when a region is used, so transforms lose nothing.
#include "shapes.h"

enum { MOST_DEPTH = 64 };

void gp_region_init(Region *r, int kind) {
    *r = (Region){.kind = kind};
    gp_path_init(&r->path, FILL_ALTERNATE);
}
void gp_region_free(Region *r) {
    gp_path_free(&r->path);
    for (int i = 0; i < 2; ++i) {
        Region *part = i ? r->b : r->a;
        if (!part) continue;
        gp_region_free(part);
        free(part);
    }
    gp_region_init(r, REGION_EMPTY);
}
int gp_region_copy(const Region *from, Region *to) {
    gp_region_init(to, from->kind);
    to->mode = from->mode;
    to->depth = from->depth;
    to->rect = from->rect;
    int status = gp_path_copy(&from->path, &to->path);
    for (int i = 0; i < 2 && !status; ++i) {
        const Region *part = i ? from->b : from->a;
        if (!part) continue;
        Region *copy = malloc(sizeof *copy);
        if (!copy) status = GP_NO_MEMORY;
        else {
            status = gp_region_copy(part, copy);
            *(i ? &to->b : &to->a) = copy;
        }
    }
    if (status) gp_region_free(to);
    return status;
}
int gp_region_set_path(Region *r, const Path *path) {
    gp_region_free(r);
    r->kind = REGION_PATH;
    return gp_path_copy(path, &r->path);
}
static float least(float a, float b) { return a < b ? a : b; }
static float most(float a, float b) { return a > b ? a : b; }
int gp_region_combine(Region *r, Region *with, int mode) {
    if (mode < COMBINE_REPLACE || mode > COMBINE_COMPLEMENT) {
        gp_region_free(with);
        return GP_INVALID;
    }
    // A single operand is the result of many operations.
    int keep = (mode == COMBINE_INTERSECT && (with->kind == REGION_INFINITE || r->kind == REGION_EMPTY)) ||
               (mode == COMBINE_UNION && (with->kind == REGION_EMPTY || r->kind == REGION_INFINITE)) ||
               ((mode == COMBINE_EXCLUDE || mode == COMBINE_XOR) && with->kind == REGION_EMPTY);
    int take = mode == COMBINE_REPLACE || (mode == COMBINE_INTERSECT && (r->kind == REGION_INFINITE || with->kind == REGION_EMPTY)) ||
               (mode == COMBINE_UNION && (r->kind == REGION_EMPTY || with->kind == REGION_INFINITE)) ||
               ((mode == COMBINE_XOR || mode == COMBINE_COMPLEMENT) && r->kind == REGION_EMPTY);
    if (keep) {
        gp_region_free(with);
        return GP_OK;
    }
    if (take) {
        gp_region_free(r);
        *r = *with;
        gp_region_init(with, REGION_EMPTY);
        return GP_OK;
    }
    if (mode == COMBINE_INTERSECT && r->kind == REGION_RECT && with->kind == REGION_RECT) {
        RectF a = r->rect, b = with->rect;
        float x = most(a.x, b.x), y = most(a.y, b.y);
        r->rect = (RectF){x, y, least(a.x + a.w, b.x + b.w) - x, least(a.y + a.h, b.y + b.h) - y};
        if (!(r->rect.w > 0 && r->rect.h > 0)) gp_region_init(r, REGION_EMPTY);
        return GP_OK;
    }
    int depth = (r->depth > with->depth ? r->depth : with->depth) + 1;
    Region *a = depth > MOST_DEPTH ? NULL : malloc(sizeof *a), *b = a ? malloc(sizeof *b) : NULL;
    if (!b) {
        if (a) free(a);
        gp_region_free(with);
        return GP_NO_MEMORY;
    }
    *a = *r;
    *b = *with;
    gp_region_init(with, REGION_EMPTY);
    gp_region_init(r, REGION_COMBINED);
    r->mode = mode;
    r->depth = depth;
    r->a = a;
    r->b = b;
    return GP_OK;
}
int gp_region_transform(Region *r, const Matrix *m) {
    int status = GP_OK;
    if (r->kind == REGION_RECT) {
        const float *v = m->m;
        if (!v[1] && !v[2]) {
            PointF a = gp_apply(m, (PointF){r->rect.x, r->rect.y});
            PointF b = gp_apply(m, (PointF){r->rect.x + r->rect.w, r->rect.y + r->rect.h});
            r->rect = (RectF){least(a.x, b.x), least(a.y, b.y), most(a.x, b.x) - least(a.x, b.x), most(a.y, b.y) - least(a.y, b.y)};
            return GP_OK;
        }
        status = gp_path_rect(&r->path, r->rect);
        r->kind = REGION_PATH;
    }
    if (r->kind == REGION_PATH) gp_path_transform(&r->path, m);
    if (!status && r->a) status = gp_region_transform(r->a, m);
    if (!status && r->b) status = gp_region_transform(r->b, m);
    return status;
}
typedef struct {
    u8 *mask;
    Span area;
} Fill;
static int fill_row(void *context, int y, int x, int count, const u8 *coverage) {
    Fill *f = context;
    u8 *row = f->mask + (size_t)(y - f->area.t) * (size_t)(f->area.r - f->area.l) + (x - f->area.l);
    for (int i = 0; i < count; ++i)
        if (coverage[i] > 127) row[i] = 1;
    return GP_OK;
}
int gp_region_mask(const Region *r, const Matrix *m, Span area, u8 *mask) {
    size_t size = (size_t)(area.r - area.l) * (size_t)(area.b - area.t);
    if (r->kind == REGION_COMBINED) {
        u8 *other = malloc(size ? size : 1);
        if (!other) return GP_NO_MEMORY;
        int status = gp_region_mask(r->a, m, area, mask);
        if (!status) status = gp_region_mask(r->b, m, area, other);
        for (size_t i = 0; i < size && !status; ++i) {
            u8 a = mask[i], b = other[i];
            mask[i] = r->mode == COMBINE_INTERSECT ? a & b : r->mode == COMBINE_UNION ? a | b : r->mode == COMBINE_XOR ? a ^ b
                    : r->mode == COMBINE_EXCLUDE ? a & !b : b & !a;
        }
        free(other);
        return status;
    }
    for (size_t i = 0; i < size; ++i) mask[i] = r->kind == REGION_INFINITE;
    if (r->kind != REGION_RECT && r->kind != REGION_PATH) return GP_OK;
    Path outline, flat;
    gp_path_init(&outline, FILL_ALTERNATE);
    int status = r->kind == REGION_RECT ? gp_path_rect(&outline, r->rect) : GP_OK;
    if (!status) status = gp_path_flatten(r->kind == REGION_RECT ? &outline : &r->path, m, .25f, &flat);
    gp_path_free(&outline);
    if (status) return status;
    Fill f = {mask, area};
    status = gp_raster(&flat, area, 0, fill_row, &f);
    gp_path_free(&flat);
    return status;
}
static const RectF everything = {-4194304, -4194304, 8388608, 8388608};
RectF gp_region_bounds(const Region *r) {
    if (r->kind == REGION_RECT) return r->rect;
    if (r->kind == REGION_PATH) return gp_path_bounds(&r->path, NULL);
    if (r->kind == REGION_INFINITE) return everything;
    if (r->kind == REGION_EMPTY) return (RectF){0, 0, 0, 0};
    RectF a = gp_region_bounds(r->a), b = gp_region_bounds(r->b);
    if (r->mode == COMBINE_EXCLUDE) return a;
    if (r->mode == COMBINE_COMPLEMENT) return b;
    float x, y, right, bottom;
    if (r->mode == COMBINE_INTERSECT) {
        x = most(a.x, b.x), y = most(a.y, b.y), right = least(a.x + a.w, b.x + b.w), bottom = least(a.y + a.h, b.y + b.h);
        if (!(right > x && bottom > y)) return (RectF){0, 0, 0, 0};
    } else {
        if (!(a.w > 0 && a.h > 0)) return b;
        if (!(b.w > 0 && b.h > 0)) return a;
        x = least(a.x, b.x), y = least(a.y, b.y), right = most(a.x + a.w, b.x + b.w), bottom = most(a.y + a.h, b.y + b.h);
    }
    return (RectF){x, y, right - x, bottom - y};
}
