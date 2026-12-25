// SPDX-License-Identifier: MIT
// What programs hold handles to: brushes, pens, and the state of a graphics
// object. The bitmap and the graphics object are in gdiplus_types.h.
#pragma once
#include "shapes.h"

Matrix gp_from_points(const RectF *r, const PointF *three);
int gp_matrix_change(Matrix *m, const Matrix *by, int order);
Matrix gp_rotation(float degrees);
int gp_round(float v);
int gdip_active(void); // a session is open

enum { BRUSH_SOLID, BRUSH_HATCH, BRUSH_TEXTURE, BRUSH_PATH, BRUSH_LINE };
enum { WRAP_TILE, WRAP_FLIP_X, WRAP_FLIP_Y, WRAP_FLIP_XY, WRAP_CLAMP };
typedef struct {
    float *places;
    void *values; // float factors, or u32 colors
    int count;
} Blend;
typedef struct {
    int kind;
    u32 argb, back; // the color, the start of a line gradient, the lines of a hatch
    int style, wrap, gamma;
    Matrix turn; // from brush to world
    Blend blend, preset;
    PointF from, to; // line gradient
    RectF rect;
    u32 *pixels; // texture, straight alpha
    int width, height;
    PointF center, focus;
    Path path;
    u32 *around;
    int around_count;
} Brush;
int gp_brush_copy(const Brush *from, Brush **out);
void gp_brush_free(Brush *b);
int gp_texture(const u32 *pixels, int width, int height, int pitch, int opaque, int wrap, Brush **out);

// A brush made ready for one drawing. Pixels are centers in device units.
typedef struct {
    const Brush *brush;
    Matrix back; // from device to brush
    Path outline; // of a path gradient, flat
    PointF origin; // of hatches
    float slope_x, slope_y, start;
} Paint;
int gp_paint_begin(Paint *p, const Brush *b, const Matrix *world, PointF origin);
u32 gp_paint_at(const Paint *p, float x, float y);
void gp_paint_end(Paint *p);
float gp_wrap(float v, float size, int mirrored); // folds a place into a tile

typedef struct {
    int refs;
    Path fill, stroke;
    int base, start, end, join;
    float inset, scale;
    int arrow, filled; // an adjustable arrow keeps its numbers
    float height, width, middle;
} LineCap;
typedef struct {
    Brush *brush;
    float width, miter, offset;
    int unit, start, end, dash_cap, dash_style, join, mode, dash_count, compound_count;
    float *dashes, *compound;
    LineCap *start_shape, *end_shape;
    Matrix turn;
} Pen;
// The outline of a line in device units.
int gp_pen_outline(const Pen *pen, const Path *path, const Matrix *world, float unit_scale, float tolerance, Path *out);

// What SaveGraphics keeps. `clip` is in device units, so that a later change
// of the world leaves it alone.
typedef struct State State;
struct State {
    Matrix world, base; // `base` is what the containers around this one add
    float page_scale;
    int page_unit, pixel_offset, contrast;
    PointI origin;
    Region clip;
    int smoothing, interpolation, compositing, quality, text_hint;
    unsigned id;
    State *below;
};
void gp_state_init(State *s);
void gp_state_free(State *s); // with everything below it

// Exported functions that other files here use.
int WIN(GdipAddPathArc, 28) GdipAddPathArc(Path *p, float x, float y, float w, float h, float start, float sweep);
int WIN(GdipAddPathBezier, 36) GdipAddPathBezier(Path *p, float a, float b, float c, float d, float e, float f, float g, float h);
int WIN(GdipAddPathBeziers, 12) GdipAddPathBeziers(Path *p, const PointF *points, int count);
int WIN(GdipAddPathBeziersI, 12) GdipAddPathBeziersI(Path *p, const PointI *points, int count);
int WIN(GdipAddPathClosedCurve, 12) GdipAddPathClosedCurve(Path *p, const PointF *points, int count);
int WIN(GdipAddPathClosedCurve2, 16) GdipAddPathClosedCurve2(Path *p, const PointF *points, int count, float tension);
int WIN(GdipAddPathClosedCurve2I, 16) GdipAddPathClosedCurve2I(Path *p, const PointI *points, int count, float tension);
int WIN(GdipAddPathClosedCurveI, 12) GdipAddPathClosedCurveI(Path *p, const PointI *points, int count);
int WIN(GdipAddPathCurve, 12) GdipAddPathCurve(Path *p, const PointF *points, int count);
int WIN(GdipAddPathCurve2, 16) GdipAddPathCurve2(Path *p, const PointF *points, int count, float tension);
int WIN(GdipAddPathCurve2I, 16) GdipAddPathCurve2I(Path *p, const PointI *points, int count, float tension);
int WIN(GdipAddPathCurve3, 24) GdipAddPathCurve3(Path *p, const PointF *points, int count, int offset, int segments, float tension);
int WIN(GdipAddPathCurve3I, 24) GdipAddPathCurve3I(Path *p, const PointI *points, int count, int offset, int segments, float tension);
int WIN(GdipAddPathCurveI, 12) GdipAddPathCurveI(Path *p, const PointI *points, int count);
int WIN(GdipAddPathEllipse, 20) GdipAddPathEllipse(Path *p, float x, float y, float w, float h);
int WIN(GdipAddPathLine, 20) GdipAddPathLine(Path *p, float a, float b, float c, float d);
int WIN(GdipAddPathLine2, 12) GdipAddPathLine2(Path *p, const PointF *points, int count);
int WIN(GdipAddPathLine2I, 12) GdipAddPathLine2I(Path *p, const PointI *points, int count);
int WIN(GdipAddPathPie, 28) GdipAddPathPie(Path *p, float x, float y, float w, float h, float start, float sweep);
int WIN(GdipAddPathPolygon, 12) GdipAddPathPolygon(Path *p, const PointF *points, int count);
int WIN(GdipAddPathPolygonI, 12) GdipAddPathPolygonI(Path *p, const PointI *points, int count);
int WIN(GdipAddPathRectangle, 20) GdipAddPathRectangle(Path *p, float x, float y, float w, float h);
int WIN(GdipGetRegionScansCount, 12) GdipGetRegionScansCount(const Region *r, int *count, const Matrix *m);
int WIN(GdipTransformMatrixPoints, 12) GdipTransformMatrixPoints(const Matrix *m, PointF *p, int n);
int WIN(GdipTransformMatrixPointsI, 12) GdipTransformMatrixPointsI(const Matrix *m, PointI *p, int n);
