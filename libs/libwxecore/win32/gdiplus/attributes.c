// SPDX-License-Identifier: MIT
// Image attributes: how colors change while a bitmap is drawn.
#include "image.h"
double pow(double, double);

static void reset(Adjustment *a) {
    if (a->remap) free(a->remap);
    *a = (Adjustment){.threshold = -1};
}
int WIN(GdipCreateImageAttributes, 4) GdipCreateImageAttributes(ImageAttributes **out) {
    if (!out) return GP_INVALID;
    *out = NULL;
    if (!gdip_active()) return UNINITIALIZED;
    ImageAttributes *a = malloc(sizeof *a);
    if (!a) return GP_NO_MEMORY;
    *a = (ImageAttributes){.wrap = WRAP_CLAMP};
    for (int i = 0; i < 5; ++i) reset(a->category + i);
    *out = a;
    return GP_OK;
}
int WIN(GdipDisposeImageAttributes, 4) GdipDisposeImageAttributes(ImageAttributes *a) {
    if (!a) return GP_INVALID;
    for (int i = 0; i < 5; ++i) reset(a->category + i);
    free(a);
    return GP_OK;
}
static int set_remap(Adjustment *a, const u32 *pairs, int count) {
    u32 *copy = malloc((size_t)count * 8);
    if (!copy) return GP_NO_MEMORY;
    for (int i = 0; i < 2 * count; ++i) copy[i] = pairs[i];
    if (a->remap) free(a->remap);
    a->remap = copy;
    a->remap_count = count;
    return GP_OK;
}
int WIN(GdipCloneImageAttributes, 8) GdipCloneImageAttributes(const ImageAttributes *a, ImageAttributes **out) {
    int status = a ? GdipCreateImageAttributes(out) : GP_INVALID;
    if (status) return status;
    ImageAttributes *copy = *out;
    *copy = *a;
    for (int i = 0; i < 5; ++i) copy->category[i].remap = NULL, copy->category[i].remap_count = 0;
    for (int i = 0; i < 5 && !status; ++i)
        if (a->category[i].remap_count) status = set_remap(copy->category + i, a->category[i].remap, a->category[i].remap_count);
    if (status) {
        GdipDisposeImageAttributes(copy);
        *out = NULL;
    }
    return status;
}
static Adjustment *category(ImageAttributes *a, unsigned type) { return a && type < 5 ? a->category + type : NULL; }
int WIN(GdipSetImageAttributesColorMatrix, 24)
GdipSetImageAttributesColorMatrix(ImageAttributes *a, unsigned type, int enable, const float *matrix, const float *gray, unsigned flags) {
    Adjustment *adj = category(a, type);
    if (!adj || (enable && (!matrix || flags > 2 || (flags == 2 && !gray)))) return GP_INVALID;
    for (int i = 0; i < 25 && enable; ++i) {
        adj->color[i] = matrix[i];
        if (flags == 2) adj->gray[i] = gray[i];
    }
    if (enable) adj->flags = (int)flags;
    adj->matrix = enable;
    return GP_OK;
}
int WIN(GdipSetImageAttributesColorKeys, 20)
GdipSetImageAttributesColorKeys(ImageAttributes *a, unsigned type, int enable, u32 low, u32 high) {
    Adjustment *adj = category(a, type);
    if (!adj) return GP_INVALID;
    adj->low = low;
    adj->high = high;
    adj->key = enable;
    return GP_OK;
}
int WIN(GdipSetImageAttributesGamma, 16) GdipSetImageAttributesGamma(ImageAttributes *a, unsigned type, int enable, float gamma) {
    Adjustment *adj = category(a, type);
    if (!adj || (enable && !(gamma > 0))) return GP_INVALID;
    adj->gamma = enable ? gamma : 0;
    return GP_OK;
}
int WIN(GdipSetImageAttributesThreshold, 16) GdipSetImageAttributesThreshold(ImageAttributes *a, unsigned type, int enable, float threshold) {
    Adjustment *adj = category(a, type);
    if (!adj) return GP_INVALID;
    adj->threshold = enable ? threshold : -1;
    return GP_OK;
}
int WIN(GdipSetImageAttributesNoOp, 12) GdipSetImageAttributesNoOp(ImageAttributes *a, unsigned type, int enable) {
    Adjustment *adj = category(a, type);
    if (!adj) return GP_INVALID;
    adj->off = enable;
    return GP_OK;
}
int WIN(GdipSetImageAttributesRemapTable, 20)
GdipSetImageAttributesRemapTable(ImageAttributes *a, unsigned type, int enable, unsigned count, const u32 *pairs) {
    Adjustment *adj = category(a, type);
    if (!adj || (enable && (!pairs || !count || count > 65536))) return GP_INVALID;
    if (enable) return set_remap(adj, pairs, (int)count);
    if (adj->remap) free(adj->remap);
    adj->remap = NULL;
    adj->remap_count = 0;
    return GP_OK;
}
int WIN(GdipSetImageAttributesToIdentity, 8) GdipSetImageAttributesToIdentity(ImageAttributes *a, unsigned type) {
    Adjustment *adj = category(a, type);
    if (!adj) return GP_INVALID;
    reset(adj);
    return GP_OK;
}
int WIN(GdipResetImageAttributes, 8) GdipResetImageAttributes(ImageAttributes *a, unsigned type) { return GdipSetImageAttributesToIdentity(a, type); }
int WIN(GdipSetImageAttributesWrapMode, 16) GdipSetImageAttributesWrapMode(ImageAttributes *a, int wrap, u32 color, int clamp) {
    if (!a || wrap < 0 || wrap > WRAP_CLAMP) return GP_INVALID;
    a->wrap = wrap;
    a->outside = color;
    a->clamp = clamp;
    return GP_OK;
}
static int used(const Adjustment *a) { return a->matrix || a->key || a->gamma > 0 || a->threshold >= 0 || a->remap_count || a->off; }
const Adjustment *gp_adjustment(const ImageAttributes *a) {
    const Adjustment *adj = !a ? NULL : used(a->category + 1) ? a->category + 1 : a->category;
    return adj && used(adj) && !adj->off ? adj : NULL;
}
// Keys and tables compare the original colors. The matrix comes after them.
u32 gp_adjust(const Adjustment *adj, u32 c) {
    for (int i = 0; i < adj->remap_count; ++i)
        if (adj->remap[2 * i] == c) {
            c = adj->remap[2 * i + 1];
            break;
        }
    if (adj->key) {
        int match = 1;
        for (int shift = 0; shift < 24; shift += 8) {
            u32 v = c >> shift & 255;
            if (v < (adj->low >> shift & 255) || v > (adj->high >> shift & 255)) match = 0;
        }
        if (match) return 0;
    }
    u32 r = c >> 16 & 255, g = c >> 8 & 255, b = c & 255;
    int gray = r == g && g == b;
    if (adj->matrix && !(gray && adj->flags == 1)) {
        const float *m = gray && adj->flags == 2 ? adj->gray : adj->color;
        u32 result = 0;
        for (int i = 0; i < 4; ++i) {
            float v = (float)r * m[i] + (float)g * m[5 + i] + (float)b * m[10 + i] + (float)(c >> 24) * m[15 + i] + 255 * m[20 + i];
            u32 channel = !(v > 0) ? 0 : v >= 255 ? 255 : (u32)(v + .5f);
            result |= channel << (i == 3 ? 24 : 16 - 8 * i);
        }
        c = result;
    }
    if (adj->gamma > 0 || adj->threshold >= 0) {
        for (int shift = 0; shift < 24; shift += 8) {
            float v = (float)(c >> shift & 255) / 255;
            if (adj->gamma > 0) v = (float)pow(v, adj->gamma);
            if (adj->threshold >= 0) v = v >= adj->threshold;
            c = (c & ~(255u << shift)) | (u32)(v * 255 + .5f) << shift;
        }
    }
    return c;
}
