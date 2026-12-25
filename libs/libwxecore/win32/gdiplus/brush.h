// SPDX-License-Identifier: MIT
// Parts that the kinds of brushes share among themselves.
#pragma once
#include "objects.h"

int gp_brush_new(int kind, Brush **out);
int gp_blend_set(Blend *b, const void *values, const float *places, int count, int bytes);
void gp_blend_free(Blend *b);

void gp_line_begin(Paint *p);
u32 gp_line_at(const Paint *p, PointF q);
u32 gp_shape_at(const Paint *p, PointF q);

#define GP_BRUSH_VALUE(Name, type, field, wanted, test) \
    int WIN(GdipSet##Name, 8) GdipSet##Name(Brush *b, type value) { \
        if (!b || b->kind != wanted || !(test)) return GP_INVALID; \
        b->field = value; \
        return GP_OK; \
    } \
    int WIN(GdipGet##Name, 8) GdipGet##Name(const Brush *b, type *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        *out = b->field; \
        return GP_OK; \
    }
#define GP_BRUSH_TRANSFORM(Name, wanted) \
    int WIN(GdipSet##Name##Transform, 8) GdipSet##Name##Transform(Brush *b, const Matrix *m) { \
        if (!b || !m || b->kind != wanted) return GP_INVALID; \
        b->turn = *m; \
        return GP_OK; \
    } \
    int WIN(GdipGet##Name##Transform, 8) GdipGet##Name##Transform(const Brush *b, Matrix *out) { \
        if (!b || !out || b->kind != wanted) return GP_INVALID; \
        *out = b->turn; \
        return GP_OK; \
    } \
    int WIN(GdipReset##Name##Transform, 4) GdipReset##Name##Transform(Brush *b) { \
        if (!b || b->kind != wanted) return GP_INVALID; \
        b->turn = gp_identity(); \
        return GP_OK; \
    } \
    int WIN(GdipMultiply##Name##Transform, 12) \
    GdipMultiply##Name##Transform(Brush *b, const Matrix *m, int order) { \
        return b && b->kind == wanted ? gp_matrix_change(&b->turn, m, order) : GP_INVALID; \
    } \
    int WIN(GdipTranslate##Name##Transform, 16) \
    GdipTranslate##Name##Transform(Brush *b, float x, float y, int order) { \
        Matrix m = {{1, 0, 0, 1, x, y}}; \
        return GdipMultiply##Name##Transform(b, &m, order); \
    } \
    int WIN(GdipScale##Name##Transform, 16) \
    GdipScale##Name##Transform(Brush *b, float x, float y, int order) { \
        Matrix m = {{x, 0, 0, y, 0, 0}}; \
        return GdipMultiply##Name##Transform(b, &m, order); \
    } \
    int WIN(GdipRotate##Name##Transform, 12) \
    GdipRotate##Name##Transform(Brush *b, float angle, int order) { \
        Matrix m = gp_rotation(angle); \
        return GdipMultiply##Name##Transform(b, &m, order); \
    }
