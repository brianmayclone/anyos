// SPDX-License-Identifier: MIT
// Brushes, pens, paths, regions and images in the form of [MS-EMFPLUS].
#include "emfplus.h"

void blob_bytes(Blob *b, const void *data, u32 bytes) {
    if (b->failed || !bytes) return;
    if (bytes > (256u << 20) - b->used) { b->failed = 1; return; }
    if (b->room - b->used < bytes) {
        u32 room = 2 * (b->used + bytes) + 64;
        u8 *next = malloc(room);
        if (!next) { b->failed = 1; return; }
        if (b->data) {
            __builtin_memcpy(next, b->data, b->used);
            free(b->data);
        }
        b->data = next, b->room = room;
    }
    __builtin_memcpy(b->data + b->used, data, bytes);
    b->used += bytes;
}
void blob_u32(Blob *b, u32 v) { blob_bytes(b, &v, 4); }
void blob_float(Blob *b, float v) { blob_bytes(b, &v, 4); }
static void pad(Blob *b) { blob_bytes(b, &(u32){0}, -b->used & 3); }
static void sized(Blob *b, Blob *part) { // a part behind its size
    pad(part);
    blob_u32(b, part->used);
    blob_bytes(b, part->data, part->used);
    b->failed |= part->failed;
    if (part->data) free(part->data);
}

void gp_store_path(Blob *b, const Path *path) {
    blob_u32(b, PLUS_VERSION);
    blob_u32(b, (u32)path->count);
    blob_u32(b, path->fill == FILL_WINDING ? 0x2000 : 0);
    blob_bytes(b, path->points, (u32)path->count * 8);
    blob_bytes(b, path->types, (u32)path->count);
    pad(b);
}
static void store_blend(Blob *b, const Blend *blend) {
    blob_u32(b, (u32)blend->count);
    blob_bytes(b, blend->places, 4 * (u32)blend->count);
    blob_bytes(b, blend->values, 4 * (u32)blend->count);
}
static void store_line(Blob *b, const Brush *s) {
    // The file knows gradients from left to right only. The transformation
    // puts that direction, and one across it, onto the real one.
    float x = s->to.x - s->from.x, y = s->to.y - s->from.y, length = (float)sqrt((double)(x * x + y * y));
    Matrix place = {{x / length, y / length, -y / length, x / length, s->from.x, s->from.y}};
    place = gp_multiply(&place, &s->turn);
    int preset = s->preset.count > 1, blend = !preset && s->blend.count > 1;
    blob_u32(b, 2 | (preset ? 4 : 0) | (blend ? 8 : 0) | (s->gamma ? 0x80 : 0));
    blob_u32(b, (u32)s->wrap);
    blob_bytes(b, &(RectF){0, 0, length, length}, 16);
    for (int i = 0; i < 2; ++i) blob_u32(b, s->argb), blob_u32(b, s->back);
    blob_bytes(b, &place, 24);
    if (preset) store_blend(b, &s->preset);
    if (blend) store_blend(b, &s->blend);
}
static void store_shape(Blob *b, const Brush *s) {
    int turned = !gp_is_identity(&s->turn), preset = s->preset.count > 1, blend = !preset && s->blend.count > 1;
    int focus = s->focus.x != 0 || s->focus.y != 0;
    blob_u32(b, 1 | (turned ? 2 : 0) | (preset ? 4 : 0) | (blend ? 8 : 0) | (focus ? 0x40 : 0) | (s->gamma ? 0x80 : 0));
    blob_u32(b, (u32)s->wrap);
    blob_u32(b, s->argb);
    blob_bytes(b, &s->center, 8);
    blob_u32(b, (u32)s->around_count);
    blob_bytes(b, s->around, 4 * (u32)s->around_count);
    Blob path = {0};
    gp_store_path(&path, &s->path);
    sized(b, &path);
    if (turned) blob_bytes(b, &s->turn, 24);
    if (preset) store_blend(b, &s->preset);
    if (blend) store_blend(b, &s->blend);
    if (focus) blob_u32(b, 2), blob_bytes(b, &s->focus, 8);
}
void gp_store_brush(Blob *b, const Brush *s) {
    blob_u32(b, PLUS_VERSION);
    blob_u32(b, (u32)s->kind);
    if (s->kind == BRUSH_SOLID) blob_u32(b, s->argb);
    else if (s->kind == BRUSH_HATCH) blob_u32(b, (u32)s->style), blob_u32(b, s->argb), blob_u32(b, s->back);
    else if (s->kind == BRUSH_LINE) store_line(b, s);
    else if (s->kind == BRUSH_PATH) store_shape(b, s);
    else {
        int turned = !gp_is_identity(&s->turn);
        Bitmap image = {.width = s->width, .height = s->height, .pitch = s->width, .pixels = s->pixels};
        blob_u32(b, turned ? 2 : 0);
        blob_u32(b, (u32)s->wrap);
        if (turned) blob_bytes(b, &s->turn, 24);
        gp_store_image(b, &image, NULL);
    }
}
static void store_cap(Blob *b, const LineCap *cap) {
    Blob part = {0};
    blob_u32(&part, PLUS_VERSION);
    if (cap->arrow) {
        blob_u32(&part, 1);
        blob_float(&part, cap->width), blob_float(&part, cap->height), blob_float(&part, cap->middle);
        blob_u32(&part, (u32)cap->filled);
        blob_u32(&part, (u32)cap->start), blob_u32(&part, (u32)cap->end), blob_u32(&part, (u32)cap->join);
        blob_float(&part, 10), blob_float(&part, cap->scale);
        for (int i = 0; i < 4; ++i) blob_u32(&part, 0); // two hot spots
    } else {
        const Path *path = cap->fill.count ? &cap->fill : &cap->stroke;
        blob_u32(&part, 0);
        blob_u32(&part, cap->fill.count ? 1 : 2);
        blob_u32(&part, (u32)cap->base), blob_float(&part, cap->inset);
        blob_u32(&part, (u32)cap->start), blob_u32(&part, (u32)cap->end), blob_u32(&part, (u32)cap->join);
        blob_float(&part, 10), blob_float(&part, cap->scale);
        for (int i = 0; i < 4; ++i) blob_u32(&part, 0);
        Blob shape = {0};
        gp_store_path(&shape, path);
        sized(&part, &shape);
    }
    sized(b, &part);
}
void gp_store_pen(Blob *b, const Pen *p) {
    int turned = !gp_is_identity(&p->turn), start = p->start && p->start != CAP_CUSTOM, end = p->end && p->end != CAP_CUSTOM;
    int first = p->start == CAP_CUSTOM && p->start_shape, last = p->end == CAP_CUSTOM && p->end_shape, custom = p->dash_count > 0;
    u32 flags = (turned ? 1 : 0) | (start ? 2 : 0) | (end ? 4 : 0) | (p->join ? 8 : 0) | (p->miter != 10 ? 0x10 : 0) | (p->dash_style ? 0x20 : 0) |
                (p->dash_cap ? 0x40 : 0) | (p->offset != 0 ? 0x80 : 0) | (custom ? 0x100 : 0) | (p->mode ? 0x200 : 0) |
                (p->compound_count ? 0x400 : 0) | (first ? 0x800 : 0) | (last ? 0x1000 : 0);
    blob_u32(b, PLUS_VERSION);
    blob_u32(b, 0);
    blob_u32(b, flags);
    blob_u32(b, (u32)p->unit);
    blob_float(b, p->width);
    if (turned) blob_bytes(b, &p->turn, 24);
    if (start) blob_u32(b, (u32)p->start);
    if (end) blob_u32(b, (u32)p->end);
    if (p->join) blob_u32(b, (u32)p->join);
    if (flags & 0x10) blob_float(b, p->miter);
    if (p->dash_style) blob_u32(b, (u32)p->dash_style);
    if (p->dash_cap) blob_u32(b, (u32)p->dash_cap);
    if (flags & 0x80) blob_float(b, p->offset);
    if (custom) blob_u32(b, (u32)p->dash_count), blob_bytes(b, p->dashes, 4 * (u32)p->dash_count);
    if (p->mode) blob_u32(b, (u32)p->mode);
    if (p->compound_count) blob_u32(b, (u32)p->compound_count), blob_bytes(b, p->compound, 4 * (u32)p->compound_count);
    if (first) store_cap(b, p->start_shape);
    if (last) store_cap(b, p->end_shape);
    gp_store_brush(b, p->brush);
}

static u32 nodes(const Region *r) { return r->kind == REGION_COMBINED ? 1 + nodes(r->a) + nodes(r->b) : 1; }
static void store_node(Blob *b, const Region *r) {
    switch (r->kind) {
    case REGION_EMPTY: blob_u32(b, 0x10000002); break;
    case REGION_INFINITE: blob_u32(b, 0x10000003); break;
    case REGION_RECT: blob_u32(b, 0x10000000), blob_bytes(b, &r->rect, 16); break;
    case REGION_PATH: {
        Blob path = {0};
        blob_u32(b, 0x10000001);
        gp_store_path(&path, &r->path);
        sized(b, &path);
        break;
    }
    default: // the numbers of the operations are those of the file
        blob_u32(b, (u32)r->mode);
        store_node(b, r->a);
        store_node(b, r->b);
    }
}
void gp_store_region(Blob *b, const Region *r) {
    blob_u32(b, PLUS_VERSION);
    blob_u32(b, nodes(r) - 1);
    store_node(b, r);
}
#ifndef _M_IX86
u32 GetEnhMetaFileBits(uintptr_t file, u32 bytes, u8 *out);
#endif
void gp_store_image(Blob *b, const Bitmap *s, const Adjustment *adjust) {
    blob_u32(b, PLUS_VERSION);
#ifndef _M_IX86
    if (s->meta) {
        u32 bytes = GetEnhMetaFileBits(s->meta->file, 0, 0);
        u8 *data = bytes ? malloc(bytes) : NULL;
        if (!data || !GetEnhMetaFileBits(s->meta->file, bytes, data)) b->failed = 1;
        blob_u32(b, 2), blob_u32(b, 3), blob_u32(b, bytes);
        if (data) blob_bytes(b, data, bytes), free(data);
        pad(b);
        return;
    }
#endif
    u32 *row = malloc((size_t)s->width * 4);
    if (!row) { b->failed = 1; return; }
    blob_u32(b, 1);
    blob_u32(b, (u32)s->width), blob_u32(b, (u32)s->height), blob_u32(b, (u32)s->width * 4);
    blob_u32(b, ARGB32), blob_u32(b, 0);
    for (int y = 0; y < s->height; ++y) {
        const u32 *from = s->pixels + (ptrdiff_t)y * s->pitch;
        for (int x = 0; x < s->width; ++x) {
            row[x] = from[x] | (s->rgb ? 0xff000000u : 0);
            if (adjust) row[x] = gp_adjust(adjust, row[x]);
        }
        blob_bytes(b, row, (u32)s->width * 4);
    }
    free(row);
}
