// SPDX-License-Identifier: MIT
// Regions of programs: the exported functions around region.c. Functions that
// ask for a graphics object are in state.c.
#include "objects.h"

static int new_region(int kind, Region **out) {
    if (!out) return GP_INVALID;
    *out = NULL;
    if (!gdip_active()) return 18;
    Region *r = malloc(sizeof *r);
    if (!r) return GP_NO_MEMORY;
    gp_region_init(r, kind);
    *out = r;
    return GP_OK;
}
int WIN(GdipCreateRegion, 4) GdipCreateRegion(Region **out) { return new_region(REGION_INFINITE, out); }
int WIN(GdipCreateRegionRect, 8) GdipCreateRegionRect(const RectF *rect, Region **out) {
    int status = rect ? new_region(REGION_RECT, out) : GP_INVALID;
    if (!status) (*out)->rect = *rect;
    return status;
}
int WIN(GdipCreateRegionRectI, 8) GdipCreateRegionRectI(const int *r, Region **out) {
    if (!r) return GP_INVALID;
    RectF rect = {(float)r[0], (float)r[1], (float)r[2], (float)r[3]};
    return GdipCreateRegionRect(&rect, out);
}
int WIN(GdipDeleteRegion, 4) GdipDeleteRegion(Region *r) {
    if (!r) return GP_INVALID;
    gp_region_free(r);
    free(r);
    return GP_OK;
}
int WIN(GdipCreateRegionPath, 8) GdipCreateRegionPath(const Path *path, Region **out) {
    int status = path ? new_region(REGION_PATH, out) : GP_INVALID;
    if (!status) status = gp_path_copy(path, &(*out)->path);
    if (status && path && out && *out) {
        GdipDeleteRegion(*out);
        *out = NULL;
    }
    return status;
}
int WIN(GdipCloneRegion, 8) GdipCloneRegion(const Region *r, Region **out) {
    int status = r ? new_region(REGION_EMPTY, out) : GP_INVALID;
    if (status) return status;
    status = gp_region_copy(r, *out);
    if (status) {
        GdipDeleteRegion(*out);
        *out = NULL;
    }
    return status;
}
int WIN(GdipSetEmpty, 4) GdipSetEmpty(Region *r) {
    if (!r) return GP_INVALID;
    gp_region_free(r);
    return GP_OK;
}
int WIN(GdipSetInfinite, 4) GdipSetInfinite(Region *r) {
    if (!r) return GP_INVALID;
    gp_region_free(r);
    r->kind = REGION_INFINITE;
    return GP_OK;
}
int WIN(GdipCombineRegionRect, 12) GdipCombineRegionRect(Region *r, const RectF *rect, int mode) {
    if (!r || !rect) return GP_INVALID;
    Region with;
    gp_region_init(&with, rect->w > 0 && rect->h > 0 ? REGION_RECT : REGION_EMPTY);
    with.rect = *rect;
    return gp_region_combine(r, &with, mode);
}
int WIN(GdipCombineRegionRectI, 12) GdipCombineRegionRectI(Region *r, const int *v, int mode) {
    if (!v) return GP_INVALID;
    RectF rect = {(float)v[0], (float)v[1], (float)v[2], (float)v[3]};
    return GdipCombineRegionRect(r, &rect, mode);
}
int WIN(GdipCombineRegionPath, 12) GdipCombineRegionPath(Region *r, const Path *path, int mode) {
    if (!r || !path) return GP_INVALID;
    Region with;
    gp_region_init(&with, REGION_EMPTY);
    int status = gp_region_set_path(&with, path);
    return status ? status : gp_region_combine(r, &with, mode);
}
int WIN(GdipCombineRegionRegion, 12) GdipCombineRegionRegion(Region *r, const Region *other, int mode) {
    if (!r || !other) return GP_INVALID;
    Region with;
    int status = gp_region_copy(other, &with);
    return status ? status : gp_region_combine(r, &with, mode);
}
int WIN(GdipTransformRegion, 8) GdipTransformRegion(Region *r, const Matrix *m) {
    return r && m ? gp_region_transform(r, m) : GP_INVALID;
}
int WIN(GdipTranslateRegion, 12) GdipTranslateRegion(Region *r, float x, float y) {
    Matrix m = {{1, 0, 0, 1, x, y}};
    return r ? gp_region_transform(r, &m) : GP_INVALID;
}
int WIN(GdipTranslateRegionI, 12) GdipTranslateRegionI(Region *r, int x, int y) {
    return GdipTranslateRegion(r, (float)x, (float)y);
}

// The part of a region that can hold pixels. An infinite one is cut to `most`.
static Span pixels_of(const Region *r, Span most) {
    RectF b = gp_region_bounds(r);
    Span s = most;
    if (b.x > (float)s.l) s.l = b.x < (float)s.r ? (int)gp_floor(b.x) : s.r;
    if (b.y > (float)s.t) s.t = b.y < (float)s.b ? (int)gp_floor(b.y) : s.b;
    if (b.x + b.w < (float)s.r) s.r = b.x + b.w > (float)s.l ? (int)gp_floor(b.x + b.w) + 1 : s.l;
    if (b.y + b.h < (float)s.b) s.b = b.y + b.h > (float)s.t ? (int)gp_floor(b.y + b.h) + 1 : s.t;
    if (s.r > most.r) s.r = most.r;
    if (s.b > most.b) s.b = most.b;
    return s;
}
static const Span reach = {-16384, -16384, 16384, 16384};
// Reports the rectangles that make up the region, top to bottom. Equal rows
// that follow each other are one row of rectangles.
int gp_region_scans(const Region *r, const Matrix *m, int (*report)(void *, Span), void *context) {
    if (r->kind == REGION_EMPTY) return GP_OK;
    if (r->kind == REGION_INFINITE) return report(context, (Span){-4194304, -4194304, 4194304, 4194304});
    Region moved;
    int status = gp_region_copy(r, &moved);
    if (!status && m) status = gp_region_transform(&moved, m);
    if (status) return status;
    Span area = pixels_of(&moved, reach);
    int width = area.r - area.l, height = area.b - area.t, band = width ? (1 << 22) / width + 1 : 1;
    u8 *mask = width > 0 && height > 0 ? malloc(((size_t)band + 1) * (size_t)width) : NULL;
    if (width > 0 && height > 0 && !mask) status = GP_NO_MEMORY;
    if (mask) {
        // `mask` starts with the row before the present one, `since` is where
        // rows like it began.
        for (int x = 0; x < width; ++x) mask[x] = 0;
        int since = area.t;
        for (int y = area.t; y <= area.b && !status; y += band) {
            int rows = area.b - y < band ? area.b - y : band;
            Span part = {area.l, y, area.r, y + rows};
            if (rows) status = gp_region_mask(&moved, NULL, part, mask + width);
            for (int k = 0; k < rows + (rows < band) && !status; ++k) {
                u8 *before = mask + (size_t)k * (size_t)width, *now = before + width;
                int same = k < rows;
                for (int x = 0; x < width && same; ++x) same = before[x] == now[x];
                if (same) continue;
                for (int x = 0; x < width && !status; ++x) {
                    int first = x;
                    while (x < width && before[x]) ++x;
                    if (x > first) status = report(context, (Span){area.l + first, since, area.l + x, y + k});
                }
                since = y + k;
            }
            for (int x = 0; x < width; ++x) mask[x] = mask[(size_t)rows * (size_t)width + (size_t)x];
            if (rows < band) break;
        }
        free(mask);
    }
    gp_region_free(&moved);
    return status;
}
typedef struct {
    int count;
    RectF *out;
    int *whole;
} Scans;
static int put_scan(void *context, Span s) {
    Scans *c = context;
    if (c->out) c->out[c->count] = (RectF){(float)s.l, (float)s.t, (float)(s.r - s.l), (float)(s.b - s.t)};
    if (c->whole) {
        int *v = c->whole + 4 * c->count;
        v[0] = s.l, v[1] = s.t, v[2] = s.r - s.l, v[3] = s.b - s.t;
    }
    ++c->count;
    return GP_OK;
}
int WIN(GdipGetRegionScansCount, 12) GdipGetRegionScansCount(const Region *r, int *count, const Matrix *m) {
    if (!r || !count) return GP_INVALID;
    Scans c = {0};
    int status = gp_region_scans(r, m, put_scan, &c);
    *count = c.count;
    return status;
}
int WIN(GdipGetRegionScans, 16) GdipGetRegionScans(const Region *r, RectF *out, int *count, const Matrix *m) {
    if (!r || !count) return GP_INVALID;
    Scans c = {.out = out};
    int status = gp_region_scans(r, m, put_scan, &c);
    *count = c.count;
    return status;
}
int WIN(GdipGetRegionScansI, 16) GdipGetRegionScansI(const Region *r, int *out, int *count, const Matrix *m) {
    if (!r || !count) return GP_INVALID;
    Scans c = {.whole = out};
    int status = gp_region_scans(r, m, put_scan, &c);
    *count = c.count;
    return status;
}

uintptr_t __stdcall CreateRectRgn(int, int, int, int);
int __stdcall CombineRgn(uintptr_t, uintptr_t, uintptr_t, int);
int __stdcall DeleteObject(uintptr_t);
u32 __stdcall GetRegionData(uintptr_t, u32, void *);
static int add_scan(void *context, Span s) {
    uintptr_t part = CreateRectRgn(s.l, s.t, s.r, s.b), *all = context;
    if (!part) return GP_NO_MEMORY;
    int ok = CombineRgn(*all, *all, part, 2) != 0; // RGN_OR
    DeleteObject(part);
    return ok ? GP_OK : GP_FAILURE;
}
// An infinite region has no HRGN, the answer for it is zero.
int gp_region_handle(const Region *r, const Matrix *m, uintptr_t *out) {
    *out = 0;
    if (r->kind == REGION_INFINITE) return GP_OK;
    uintptr_t all = CreateRectRgn(0, 0, 0, 0);
    if (!all) return GP_NO_MEMORY;
    int status = gp_region_scans(r, m, add_scan, &all);
    if (status) DeleteObject(all);
    else *out = all;
    return status;
}
int gp_region_from_handle(uintptr_t handle, Region *out) {
    gp_region_init(out, REGION_EMPTY);
    u32 size = handle ? GetRegionData(handle, 0, NULL) : 0;
    if (size < 32) return GP_INVALID;
    u32 *data = malloc(size);
    if (!data) return GP_NO_MEMORY;
    int status = GetRegionData(handle, size, data) ? GP_OK : GP_INVALID; // RGNDATAHEADER, then rectangles
    u32 count = status ? 0 : data[2];
    if (count > (size - 32) / 16) count = 0;
    const int *r = (const int *)(data + 8);
    for (u32 i = 0; i < count && !status; ++i, r += 4)
        status = gp_path_rect(&out->path, (RectF){(float)r[0], (float)r[1], (float)(r[2] - r[0]), (float)(r[3] - r[1])});
    out->kind = count ? REGION_PATH : REGION_EMPTY;
    free(data);
    if (status) gp_region_free(out);
    return status;
}
int WIN(GdipCreateRegionHrgn, 8) GdipCreateRegionHrgn(uintptr_t handle, Region **out) {
    int status = new_region(REGION_EMPTY, out);
    if (status) return status;
    status = gp_region_from_handle(handle, *out);
    if (status) {
        GdipDeleteRegion(*out);
        *out = NULL;
    }
    return status;
}
