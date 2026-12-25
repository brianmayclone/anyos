// SPDX-License-Identifier: MIT
// Metafiles of GDI+: an enhanced metafile whose comments hold the records of
// [MS-EMFPLUS]. A graphics object of one writes records instead of pixels.
#pragma once
#include "image.h"

enum {
    PLUS_HEADER = 0x4001, PLUS_END, PLUS_COMMENT, PLUS_GET_DC, PLUS_OBJECT = 0x4008, PLUS_CLEAR, PLUS_FILL_RECTS,
    PLUS_DRAW_RECTS, PLUS_FILL_POLYGON, PLUS_DRAW_LINES, PLUS_FILL_ELLIPSE, PLUS_DRAW_ELLIPSE, PLUS_FILL_PIE,
    PLUS_DRAW_PIE, PLUS_DRAW_ARC, PLUS_FILL_REGION, PLUS_FILL_PATH, PLUS_DRAW_PATH, PLUS_FILL_CURVE, PLUS_DRAW_CLOSED,
    PLUS_DRAW_CURVE, PLUS_DRAW_BEZIERS, PLUS_DRAW_IMAGE, PLUS_DRAW_IMAGE_POINTS, PLUS_DRAW_STRING, PLUS_ORIGIN,
    PLUS_SMOOTHING, PLUS_TEXT_HINT, PLUS_CONTRAST, PLUS_INTERPOLATION, PLUS_PIXEL_OFFSET, PLUS_COMPOSITING,
    PLUS_QUALITY, PLUS_SAVE, PLUS_RESTORE, PLUS_BEGIN, PLUS_BEGIN_PLAIN, PLUS_END_CONTAINER, PLUS_SET_WORLD,
    PLUS_RESET_WORLD, PLUS_MULTIPLY_WORLD, PLUS_TRANSLATE_WORLD, PLUS_SCALE_WORLD, PLUS_ROTATE_WORLD, PLUS_PAGE,
    PLUS_RESET_CLIP, PLUS_CLIP_RECT, PLUS_CLIP_PATH, PLUS_CLIP_REGION, PLUS_CLIP_OFFSET
};
enum { OBJECT_BRUSH = 1, OBJECT_PEN, OBJECT_PATH, OBJECT_REGION, OBJECT_IMAGE, OBJECT_ATTRIBUTES = 8 };
enum { EMF_ONLY = 3, EMF_PLUS_ONLY, EMF_PLUS_DUAL };
enum { PLUS_VERSION = 0xdbc01002u, PLUS_OBJECTS = 64, PLUS_SOLID = 0x8000 };

typedef struct {
    u8 *data;
    u32 used, room;
    int failed;
} Blob;
void blob_bytes(Blob *b, const void *data, u32 bytes);
void blob_u32(Blob *b, u32 v);
void blob_float(Blob *b, float v);
// One object as it lies in the file
void gp_store_path(Blob *b, const Path *path);
void gp_store_brush(Blob *b, const Brush *brush);
void gp_store_pen(Blob *b, const Pen *pen);
void gp_store_region(Blob *b, const Region *region);
int gp_load_region(const u8 *data, u32 bytes, Region *out);
void gp_store_image(Blob *b, const Bitmap *image, const Adjustment *adjust);

typedef struct Metafile {
    uintptr_t file; // HENHMETAFILE, once it is complete
    uintptr_t dc;   // while a graphics object records
    int type, ready; // `ready` lets one graphics object record
    float dpi_x, dpi_y;
    void *stream; // receives the finished file
    struct { u8 *data; u32 bytes, used; } kept[PLUS_OBJECTS]; // what the file has under each number
    u32 clock;
} Metafile;

#ifdef _M_IX86
#define GP_META(g) ((Metafile *)0) // PE32 has no metafiles yet
#else
#define GP_META(g) ((g)->target->meta)
#endif
int gp_meta_state(Graphics *g, int type, int flags, const void *data, u32 bytes);
int gp_meta_world(Graphics *g);
int gp_meta_page(Graphics *g);
int gp_meta_fill(Graphics *g, const Path *path, const Brush *brush);
int gp_meta_draw(Graphics *g, const Path *path, const Pen *pen);
int gp_meta_clip(Graphics *g, const Region *region, int mode);
int gp_meta_image(Graphics *g, const Bitmap *image, const PointF *to, RectF from, const ImageAttributes *attributes);
int gp_meta_clone(const Bitmap *image, Bitmap **out);
int gp_meta_finish(Graphics *g); // the graphics object goes away
void gp_meta_free(Metafile *m);
int gp_meta_size(const Bitmap *image, float *w, float *h); // in 0.01 mm
