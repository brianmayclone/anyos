// SPDX-License-Identifier: MIT
// Iterators over the figures, markers and segments of a path.
#include "objects.h"

typedef struct {
    Path path;
    int figure, marker; // where the next one begins
    int part, part_end; // within the present figure
} Iterator;

int WIN(GdipCreatePathIter, 8) GdipCreatePathIter(Iterator **out, const Path *p) {
    if (!out) return GP_INVALID;
    *out = NULL;
    Iterator *it = malloc(sizeof *it);
    if (!it) return GP_NO_MEMORY;
    *it = (Iterator){0};
    gp_path_init(&it->path, FILL_ALTERNATE);
    int status = p ? gp_path_copy(p, &it->path) : GP_OK;
    if (status) free(it);
    else *out = it;
    return status;
}
int WIN(GdipDeletePathIter, 4) GdipDeletePathIter(Iterator *it) {
    if (!it) return GP_INVALID;
    gp_path_free(&it->path);
    free(it);
    return GP_OK;
}
int WIN(GdipPathIterRewind, 4) GdipPathIterRewind(Iterator *it) {
    if (!it) return GP_INVALID;
    it->figure = it->marker = it->part = it->part_end = 0;
    return GP_OK;
}
int WIN(GdipPathIterIsValid, 8) GdipPathIterIsValid(const Iterator *it, int *out) {
    if (!it || !out) return GP_INVALID;
    *out = 1;
    return GP_OK;
}
int WIN(GdipPathIterGetCount, 8) GdipPathIterGetCount(const Iterator *it, int *out) {
    if (!it || !out) return GP_INVALID;
    *out = it->path.count;
    return GP_OK;
}
int WIN(GdipPathIterGetSubpathCount, 8) GdipPathIterGetSubpathCount(const Iterator *it, int *out) {
    if (!it || !out) return GP_INVALID;
    *out = 0;
    for (int i = 0; i < it->path.count; ++i) *out += (it->path.types[i] & PT_KIND) == PT_START;
    return GP_OK;
}
int WIN(GdipPathIterHasCurve, 8) GdipPathIterHasCurve(const Iterator *it, int *out) {
    if (!it || !out) return GP_INVALID;
    *out = 0;
    for (int i = 0; i < it->path.count; ++i) *out |= (it->path.types[i] & PT_KIND) == PT_BEZIER;
    return GP_OK;
}
static int copy(const Path *p, int first, int last, PointF *points, u8 *types) {
    for (int i = first; i <= last; ++i) points[i - first] = p->points[i], types[i - first] = p->types[i];
    return last - first + 1;
}
int WIN(GdipPathIterCopyData, 24)
GdipPathIterCopyData(const Iterator *it, int *done, PointF *points, u8 *types, int first, int last) {
    if (!it || !done || !points || !types || first < 0 || last >= it->path.count || first > last) return GP_INVALID;
    *done = copy(&it->path, first, last, points, types);
    return GP_OK;
}
int WIN(GdipPathIterEnumerate, 20)
GdipPathIterEnumerate(const Iterator *it, int *done, PointF *points, u8 *types, int count) {
    if (!it || !done || !points || !types || count < 0) return GP_INVALID;
    if (count > it->path.count) count = it->path.count;
    *done = copy(&it->path, 0, count - 1, points, types);
    return GP_OK;
}
int WIN(GdipPathIterNextSubpath, 20)
GdipPathIterNextSubpath(Iterator *it, int *count, int *first, int *last, int *closed) {
    if (!it || !count || !first || !last || !closed) return GP_INVALID;
    const Path *p = &it->path;
    *count = *first = *last = 0;
    *closed = 1;
    if (it->figure >= p->count) return GP_OK;
    int end = it->figure + 1;
    while (end < p->count && (p->types[end] & PT_KIND) != PT_START) ++end;
    *first = it->part = it->figure;
    *last = end - 1;
    *count = end - it->figure;
    *closed = !!(p->types[end - 1] & PT_CLOSE);
    it->figure = it->part_end = end;
    return GP_OK;
}
static int put_path(const Iterator *it, Path *to, int first, int count) {
    if (!to) return GP_OK;
    gp_path_free(to);
    to->fill = it->path.fill;
    int status = GP_OK;
    for (int i = first; i < first + count && !status; ++i)
        status = gp_path_add(to, it->path.points[i], i == first ? (u8)((it->path.types[i] & ~PT_KIND) | PT_START) : it->path.types[i]);
    return status;
}
int WIN(GdipPathIterNextSubpathPath, 16) GdipPathIterNextSubpathPath(Iterator *it, int *count, Path *to, int *closed) {
    int first, last, status = GdipPathIterNextSubpath(it, count, &first, &last, closed);
    return status ? status : put_path(it, to, first, *count);
}
int WIN(GdipPathIterNextMarker, 16) GdipPathIterNextMarker(Iterator *it, int *count, int *first, int *last) {
    if (!it || !count || !first || !last) return GP_INVALID;
    const Path *p = &it->path;
    *count = 0;
    if (it->marker >= p->count) return GP_OK;
    int end = it->marker;
    while (end < p->count - 1 && !(p->types[end] & PT_MARKER)) ++end;
    *first = it->marker;
    *last = end;
    *count = end + 1 - it->marker;
    it->marker = end + 1;
    return GP_OK;
}
int WIN(GdipPathIterNextMarkerPath, 12) GdipPathIterNextMarkerPath(Iterator *it, int *count, Path *to) {
    int first = 0, last, status = GdipPathIterNextMarker(it, count, &first, &last);
    return status ? status : put_path(it, to, first, *count);
}
// Runs of the same type within the figure of the last NextSubpath.
int WIN(GdipPathIterNextPathType, 20)
GdipPathIterNextPathType(Iterator *it, int *count, u8 *type, int *first, int *last) {
    if (!it || !count || !type || !first || !last) return GP_INVALID;
    const Path *p = &it->path;
    *count = 0;
    if (it->part + 1 >= it->part_end) return GP_OK;
    int end = it->part + 1;
    *type = p->types[end] & PT_KIND;
    while (end + 1 < it->part_end && (p->types[end + 1] & PT_KIND) == *type) ++end;
    *first = it->part;
    *last = it->part = end;
    *count = end - *first + 1;
    return GP_OK;
}
