// SPDX-License-Identifier: MIT
#include "shapes.h"

Matrix gp_identity(void) { return (Matrix){{1, 0, 0, 1, 0, 0}}; }
Matrix gp_multiply(const Matrix *first, const Matrix *then) {
    const float *a = first->m, *b = then->m;
    return (Matrix){{a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2],
                     a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]}};
}
int gp_invert(Matrix *m) {
    double a = m->m[0], b = m->m[1], c = m->m[2], d = m->m[3], x = m->m[4], y = m->m[5], det = a * d - b * c;
    if (!(det > 1e-20 || det < -1e-20)) return 0;
    *m = (Matrix){{(float)(d / det), (float)(-b / det), (float)(-c / det), (float)(a / det),
                   (float)((c * y - d * x) / det), (float)((b * x - a * y) / det)}};
    return 1;
}
int gp_is_identity(const Matrix *m) {
    return m->m[0] == 1 && !m->m[1] && !m->m[2] && m->m[3] == 1 && !m->m[4] && !m->m[5];
}
PointF gp_apply(const Matrix *m, PointF p) {
    return (PointF){p.x * m->m[0] + p.y * m->m[2] + m->m[4], p.x * m->m[1] + p.y * m->m[3] + m->m[5]};
}
float gp_scale_of(const Matrix *m) {
    double det = (double)m->m[0] * m->m[3] - (double)m->m[1] * m->m[2];
    return (float)sqrt(det < 0 ? -det : det);
}
float gp_floor(float v) {
    if (!(v > -1e9f && v < 1e9f)) return v;
    int n = (int)v;
    return (float)(n > v ? n - 1 : n);
}

#ifndef WXE_HOST_TEST
#include "objects.h"
static int is_finite(const Matrix *m) {
    float sum = 0;
    for (int i = 0; i < 6; ++i) sum += m->m[i] * 0;
    return sum == 0;
}
int WIN(GdipCreateMatrix2, 28)
GdipCreateMatrix2(float a, float b, float c, float d, float x, float y, Matrix **out) {
    if (!out) return GP_INVALID;
    *out = malloc(sizeof **out);
    if (!*out) return GP_NO_MEMORY;
    **out = (Matrix){{a, b, c, d, x, y}};
    return GP_OK;
}
int WIN(GdipCreateMatrix, 4) GdipCreateMatrix(Matrix **out) { return GdipCreateMatrix2(1, 0, 0, 1, 0, 0, out); }
// The matrix that maps a rectangle to a parallelogram of three points.
int WIN(GdipCreateMatrix3, 12) GdipCreateMatrix3(const RectF *r, const PointF *p, Matrix **out) {
    if (!r || !p || !out || !r->w || !r->h) return GP_INVALID;
    Matrix m = gp_from_points(r, p);
    return GdipCreateMatrix2(m.m[0], m.m[1], m.m[2], m.m[3], m.m[4], m.m[5], out);
}
Matrix gp_from_points(const RectF *r, const PointF *p) {
    float a = (p[1].x - p[0].x) / r->w, b = (p[1].y - p[0].y) / r->w;
    float c = (p[2].x - p[0].x) / r->h, d = (p[2].y - p[0].y) / r->h;
    return (Matrix){{a, b, c, d, p[0].x - r->x * a - r->y * c, p[0].y - r->x * b - r->y * d}};
}
int WIN(GdipCreateMatrix3I, 12) GdipCreateMatrix3I(const int *r, const PointI *p, Matrix **out) {
    if (!r || !p) return GP_INVALID;
    RectF rect = {(float)r[0], (float)r[1], (float)r[2], (float)r[3]};
    PointF at[3];
    for (int i = 0; i < 3; ++i) at[i] = (PointF){(float)p[i].x, (float)p[i].y};
    return GdipCreateMatrix3(&rect, at, out);
}
int WIN(GdipCloneMatrix, 8) GdipCloneMatrix(const Matrix *m, Matrix **out) {
    return m ? GdipCreateMatrix2(m->m[0], m->m[1], m->m[2], m->m[3], m->m[4], m->m[5], out) : GP_INVALID;
}
int WIN(GdipDeleteMatrix, 4) GdipDeleteMatrix(Matrix *m) {
    if (!m) return GP_INVALID;
    free(m);
    return GP_OK;
}
int WIN(GdipSetMatrixElements, 28)
GdipSetMatrixElements(Matrix *m, float a, float b, float c, float d, float x, float y) {
    if (!m) return GP_INVALID;
    *m = (Matrix){{a, b, c, d, x, y}};
    return GP_OK;
}
int WIN(GdipGetMatrixElements, 8) GdipGetMatrixElements(const Matrix *m, float *out) {
    if (!m || !out) return GP_INVALID;
    for (int i = 0; i < 6; ++i) out[i] = m->m[i];
    return GP_OK;
}
// Every change can go before (order 0) or after the present matrix.
int gp_matrix_change(Matrix *m, const Matrix *by, int order) {
    if (!m || !by || order < 0 || order > 1) return GP_INVALID;
    Matrix next = order ? gp_multiply(m, by) : gp_multiply(by, m);
    if (!is_finite(&next)) return GP_INVALID;
    *m = next;
    return GP_OK;
}
Matrix gp_rotation(float degrees) {
    double angle = degrees * 3.14159265358979323846 / 180;
    float c = (float)cos(angle), s = (float)sin(angle);
    return (Matrix){{c, s, -s, c, 0, 0}};
}
int WIN(GdipMultiplyMatrix, 12) GdipMultiplyMatrix(Matrix *m, const Matrix *by, int order) {
    return gp_matrix_change(m, by, order);
}
int WIN(GdipTranslateMatrix, 16) GdipTranslateMatrix(Matrix *m, float x, float y, int order) {
    Matrix by = {{1, 0, 0, 1, x, y}};
    return gp_matrix_change(m, &by, order);
}
int WIN(GdipScaleMatrix, 16) GdipScaleMatrix(Matrix *m, float x, float y, int order) {
    Matrix by = {{x, 0, 0, y, 0, 0}};
    return gp_matrix_change(m, &by, order);
}
int WIN(GdipRotateMatrix, 12) GdipRotateMatrix(Matrix *m, float angle, int order) {
    Matrix by = gp_rotation(angle);
    return gp_matrix_change(m, &by, order);
}
int WIN(GdipShearMatrix, 16) GdipShearMatrix(Matrix *m, float x, float y, int order) {
    Matrix by = {{1, y, x, 1, 0, 0}};
    return gp_matrix_change(m, &by, order);
}
int WIN(GdipInvertMatrix, 4) GdipInvertMatrix(Matrix *m) { return m && gp_invert(m) ? GP_OK : GP_INVALID; }
int WIN(GdipIsMatrixInvertible, 8) GdipIsMatrixInvertible(const Matrix *m, int *out) {
    if (!m || !out) return GP_INVALID;
    Matrix copy = *m;
    *out = gp_invert(&copy);
    return GP_OK;
}
int WIN(GdipIsMatrixIdentity, 8) GdipIsMatrixIdentity(const Matrix *m, int *out) {
    if (!m || !out) return GP_INVALID;
    *out = gp_is_identity(m);
    return GP_OK;
}
int WIN(GdipIsMatrixEqual, 12) GdipIsMatrixEqual(const Matrix *a, const Matrix *b, int *out) {
    if (!a || !b || !out) return GP_INVALID;
    *out = 1;
    for (int i = 0; i < 6; ++i)
        if (a->m[i] != b->m[i]) *out = 0;
    return GP_OK;
}
static PointF turn(const Matrix *m, PointF p, int vector) {
    PointF q = gp_apply(m, p);
    return vector ? (PointF){q.x - m->m[4], q.y - m->m[5]} : q;
}
static int points_f(const Matrix *m, PointF *p, int n, int vector) {
    if (!m || !p || n <= 0) return GP_INVALID;
    for (int i = 0; i < n; ++i) p[i] = turn(m, p[i], vector);
    return GP_OK;
}
int gp_round(float v) { return (int)gp_floor(v + .5f); }
static int points_i(const Matrix *m, PointI *p, int n, int vector) {
    if (!m || !p || n <= 0) return GP_INVALID;
    for (int i = 0; i < n; ++i) {
        PointF q = turn(m, (PointF){(float)p[i].x, (float)p[i].y}, vector);
        p[i] = (PointI){gp_round(q.x), gp_round(q.y)};
    }
    return GP_OK;
}
int WIN(GdipTransformMatrixPoints, 12) GdipTransformMatrixPoints(const Matrix *m, PointF *p, int n) { return points_f(m, p, n, 0); }
int WIN(GdipTransformMatrixPointsI, 12) GdipTransformMatrixPointsI(const Matrix *m, PointI *p, int n) { return points_i(m, p, n, 0); }
int WIN(GdipVectorTransformMatrixPoints, 12) GdipVectorTransformMatrixPoints(const Matrix *m, PointF *p, int n) { return points_f(m, p, n, 1); }
int WIN(GdipVectorTransformMatrixPointsI, 12) GdipVectorTransformMatrixPointsI(const Matrix *m, PointI *p, int n) { return points_i(m, p, n, 1); }
#endif
