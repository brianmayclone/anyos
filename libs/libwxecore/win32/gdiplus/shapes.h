// SPDX-License-Identifier: MIT
// GDI+ geometry: matrices, paths, regions and the scan conversion of them.
// Nothing here knows a device, so that the host tests can use it as well.
#pragma once
#ifdef WXE_HOST_TEST
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
#define WIN(name, bytes)
#define __stdcall
#else
#include "../dispatcher.h"
#endif
typedef uint8_t u8;
void *malloc(size_t);
void free(void *);
double sin(double), cos(double), sqrt(double), atan2(double, double), acos(double);

enum { GP_OK, GP_FAILURE, GP_INVALID, GP_NO_MEMORY, GP_BUSY, GP_SMALL_BUFFER, GP_UNSUPPORTED };

typedef struct { float x, y; } PointF;
typedef struct { int x, y; } PointI;
typedef struct { float x, y, w, h; } RectF;
typedef struct { int l, t, r, b; } Span; // device pixels, right and bottom excluded

// x' = x * m[0] + y * m[2] + m[4], y' = x * m[1] + y * m[3] + m[5]
typedef struct { float m[6]; } Matrix;
Matrix gp_identity(void);
Matrix gp_multiply(const Matrix *first, const Matrix *then);
int gp_invert(Matrix *m); // 0 if there is no inverse
int gp_is_identity(const Matrix *m);
PointF gp_apply(const Matrix *m, PointF p);
float gp_scale_of(const Matrix *m); // mean factor of lengths
float gp_floor(float v);

enum { PT_START, PT_LINE, PT_BEZIER = 3, PT_KIND = 7, PT_DASH = 0x10, PT_MARKER = 0x20, PT_CLOSE = 0x80 };
enum { FILL_ALTERNATE, FILL_WINDING };
typedef struct {
    PointF *points;
    u8 *types;
    int count, room, fill;
    int fresh; // the next segment starts a figure
} Path;
void gp_path_init(Path *p, int fill);
void gp_path_free(Path *p);
int gp_path_copy(const Path *from, Path *to);
int gp_path_add(Path *p, PointF at, u8 type);
int gp_path_segment(Path *p, const PointF *points, int count, u8 kind); // continues the figure
int gp_path_closed(Path *p, const PointF *points, int count, u8 kind);  // a figure of its own
int gp_path_rect(Path *p, RectF r);
int gp_path_arc(Path *p, RectF r, float start, float sweep, int closed);
void gp_path_transform(Path *p, const Matrix *m);
int gp_path_flatten(const Path *p, const Matrix *m, float tolerance, Path *out);
RectF gp_path_bounds(const Path *p, const Matrix *m);

enum { CAP_FLAT, CAP_SQUARE, CAP_ROUND, CAP_TRIANGLE, CAP_NO_ANCHOR = 0x10, CAP_SQUARE_ANCHOR, CAP_ROUND_ANCHOR,
       CAP_DIAMOND_ANCHOR, CAP_ARROW_ANCHOR, CAP_CUSTOM = 0xff };
enum { JOIN_MITER, JOIN_BEVEL, JOIN_ROUND, JOIN_MITER_CLIPPED };
typedef struct {
    float width, miter, dash_offset;
    int start, end, dash_cap, join;
    const float *dashes; // in widths of the pen
    int dash_count;
} Stroke;
// The outline of a flattened path, as overlapping figures for FILL_WINDING.
int gp_stroke(const Path *flat, const Stroke *pen, Path *out);

// Calls row() for each line with coverage from 0 to 255. The path is flat and
// in device units. A row function returns a status, anything but GP_OK ends it.
typedef int (*RowFn)(void *context, int y, int x, int count, const u8 *coverage);
int gp_raster(const Path *flat, Span clip, int smooth, RowFn row, void *context);
int gp_path_contains(const Path *flat, PointF at);

enum { REGION_EMPTY, REGION_INFINITE, REGION_RECT, REGION_PATH, REGION_COMBINED };
enum { COMBINE_REPLACE, COMBINE_INTERSECT, COMBINE_UNION, COMBINE_XOR, COMBINE_EXCLUDE, COMBINE_COMPLEMENT };
typedef struct Region Region;
struct Region {
    int kind, mode, depth;
    RectF rect;
    Path path;
    Region *a, *b;
};
void gp_region_init(Region *r, int kind);
void gp_region_free(Region *r);
int gp_region_copy(const Region *from, Region *to);
int gp_region_set_path(Region *r, const Path *path);
int gp_region_combine(Region *r, Region *with, int mode); // takes over the contents of `with`
int gp_region_transform(Region *r, const Matrix *m);
// One byte for each pixel of `area`, 1 inside of the region.
int gp_region_mask(const Region *r, const Matrix *m, Span area, u8 *mask);
RectF gp_region_bounds(const Region *r);
