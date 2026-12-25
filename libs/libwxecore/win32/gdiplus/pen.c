// SPDX-License-Identifier: MIT
// Pens and the shapes at the ends of lines.
#include "objects.h"

enum { UNIT_WORLD, UNIT_DISPLAY, UNIT_PIXEL };

static int copy_floats(float **out, const float *from, int count) {
    float *next = count ? malloc((size_t)count * sizeof *next) : NULL;
    if (count && !next) return GP_NO_MEMORY;
    for (int i = 0; i < count; ++i) next[i] = from[i];
    if (*out) free(*out);
    *out = next;
    return GP_OK;
}
static void cap_release(LineCap *cap) {
    if (!cap || __atomic_sub_fetch(&cap->refs, 1, __ATOMIC_ACQ_REL)) return;
    gp_path_free(&cap->fill);
    gp_path_free(&cap->stroke);
    free(cap);
}
static LineCap *cap_keep(LineCap *cap) {
    if (cap) __atomic_add_fetch(&cap->refs, 1, __ATOMIC_ACQ_REL);
    return cap;
}
int WIN(GdipCreatePen2, 16) GdipCreatePen2(const Brush *brush, float width, int unit, Pen **out) {
    if (!out) return GP_INVALID;
    *out = NULL;
    if (!brush || unit < 0 || unit > 6 || unit == UNIT_DISPLAY) return GP_INVALID;
    if (!gdip_active()) return 18;
    Pen *pen = malloc(sizeof *pen);
    if (!pen) return GP_NO_MEMORY;
    *pen = (Pen){.width = width < 0 ? -width : width, .miter = 10, .unit = unit, .turn = gp_identity()};
    int status = gp_brush_copy(brush, &pen->brush);
    if (status) free(pen);
    else *out = pen;
    return status;
}
int WIN(GdipCreatePen1, 16) GdipCreatePen1(u32 color, float width, int unit, Pen **out) {
    Brush solid = {.kind = BRUSH_SOLID, .argb = color, .turn = gp_identity()};
    return GdipCreatePen2(&solid, width, unit, out);
}
int WIN(GdipDeletePen, 4) GdipDeletePen(Pen *pen) {
    if (!pen) return GP_INVALID;
    gp_brush_free(pen->brush);
    if (pen->dashes) free(pen->dashes);
    if (pen->compound) free(pen->compound);
    cap_release(pen->start_shape);
    cap_release(pen->end_shape);
    free(pen);
    return GP_OK;
}
int WIN(GdipClonePen, 8) GdipClonePen(const Pen *pen, Pen **out) {
    if (!pen || !out) return GP_INVALID;
    *out = NULL;
    Pen *copy = malloc(sizeof *copy);
    if (!copy) return GP_NO_MEMORY;
    *copy = *pen;
    copy->brush = NULL;
    copy->dashes = copy->compound = NULL;
    cap_keep(copy->start_shape);
    cap_keep(copy->end_shape);
    int status = gp_brush_copy(pen->brush, &copy->brush);
    if (!status) status = copy_floats(&copy->dashes, pen->dashes, pen->dash_count);
    if (!status) status = copy_floats(&copy->compound, pen->compound, pen->compound_count);
    if (status) GdipDeletePen(copy);
    else *out = copy;
    return status;
}
#define PEN_VALUE(Name, type, field, test) \
    int WIN(GdipSetPen##Name, 8) GdipSetPen##Name(Pen *pen, type value) { \
        if (!pen || !(test)) return GP_INVALID; \
        pen->field = value; \
        return GP_OK; \
    } \
    int WIN(GdipGetPen##Name, 8) GdipGetPen##Name(const Pen *pen, type *out) { \
        if (!pen || !out) return GP_INVALID; \
        *out = pen->field; \
        return GP_OK; \
    }
PEN_VALUE(Width, float, width, value >= 0)
PEN_VALUE(Unit, int, unit, value >= 0 && value <= 6 && value != UNIT_DISPLAY)
PEN_VALUE(LineJoin, int, join, value >= 0 && value <= 3)
PEN_VALUE(MiterLimit, float, miter, value == value)
PEN_VALUE(DashOffset, float, offset, value == value)
PEN_VALUE(DashCap197819, int, dash_cap, value >= 0 && value <= 3)
PEN_VALUE(Mode, int, mode, value >= 0 && value <= 1)
#undef PEN_VALUE
#define PEN_END(Name, kind, shape) \
    int WIN(GdipSetPen##Name##Cap, 8) GdipSetPen##Name##Cap(Pen *pen, int value) { \
        if (!pen) return GP_INVALID; \
        pen->kind = value; \
        cap_release(pen->shape); \
        pen->shape = NULL; \
        return GP_OK; \
    } \
    int WIN(GdipGetPen##Name##Cap, 8) GdipGetPen##Name##Cap(const Pen *pen, int *out) { \
        if (!pen || !out) return GP_INVALID; \
        *out = pen->kind; \
        return GP_OK; \
    } \
    int WIN(GdipSetPenCustom##Name##Cap, 8) GdipSetPenCustom##Name##Cap(Pen *pen, LineCap *cap) { \
        if (!pen) return GP_INVALID; \
        LineCap *copy = NULL; \
        int status = cap ? GdipCloneCustomLineCap(cap, &copy) : GP_OK; \
        if (status) return status; \
        cap_release(pen->shape); \
        pen->shape = copy; \
        pen->kind = cap ? CAP_CUSTOM : CAP_FLAT; \
        return GP_OK; \
    } \
    int WIN(GdipGetPenCustom##Name##Cap, 8) GdipGetPenCustom##Name##Cap(const Pen *pen, LineCap **out) { \
        if (!pen || !out) return GP_INVALID; \
        *out = NULL; \
        return pen->shape ? GdipCloneCustomLineCap(pen->shape, out) : GP_OK; \
    }
int WIN(GdipCloneCustomLineCap, 8) GdipCloneCustomLineCap(const LineCap *cap, LineCap **out);
PEN_END(Start, start, start_shape)
PEN_END(End, end, end_shape)
#undef PEN_END
int WIN(GdipSetPenLineCap197819, 16) GdipSetPenLineCap197819(Pen *pen, int start, int end, int dash) {
    int status = GdipSetPenDashCap197819(pen, dash);
    if (!status) status = GdipSetPenStartCap(pen, start);
    return status ? status : GdipSetPenEndCap(pen, end);
}
int WIN(GdipSetPenColor, 8) GdipSetPenColor(Pen *pen, u32 color) {
    if (!pen || pen->brush->kind != BRUSH_SOLID) return GP_INVALID;
    pen->brush->argb = color;
    return GP_OK;
}
int WIN(GdipGetPenColor, 8) GdipGetPenColor(const Pen *pen, u32 *out) {
    if (!pen || !out || pen->brush->kind != BRUSH_SOLID) return GP_INVALID;
    *out = pen->brush->argb;
    return GP_OK;
}
int WIN(GdipSetPenBrushFill, 8) GdipSetPenBrushFill(Pen *pen, const Brush *brush) {
    Brush *copy;
    int status = pen && brush ? gp_brush_copy(brush, &copy) : GP_INVALID;
    if (status) return status;
    gp_brush_free(pen->brush);
    pen->brush = copy;
    return GP_OK;
}
int WIN(GdipGetPenBrushFill, 8) GdipGetPenBrushFill(const Pen *pen, Brush **out) {
    return pen && out ? gp_brush_copy(pen->brush, out) : GP_INVALID;
}
int WIN(GdipGetPenFillType, 8) GdipGetPenFillType(const Pen *pen, int *out) {
    if (!pen || !out) return GP_INVALID;
    *out = pen->brush->kind;
    return GP_OK;
}
int WIN(GdipSetPenDashStyle, 8) GdipSetPenDashStyle(Pen *pen, int style) {
    static const float dashes[] = {3, 1, 1, 1, 1, 1}; // dash, then dots
    static const u8 first[] = {0, 0, 2, 0, 0}, count[] = {0, 2, 2, 4, 6};
    if (!pen || style < 0 || style > 5) return GP_INVALID;
    if (style < 5) {
        int status = copy_floats(&pen->dashes, dashes + first[style], count[style]);
        if (status) return status;
        pen->dash_count = count[style];
    }
    pen->dash_style = style;
    return GP_OK;
}
int WIN(GdipGetPenDashStyle, 8) GdipGetPenDashStyle(const Pen *pen, int *out) {
    if (!pen || !out) return GP_INVALID;
    *out = pen->dash_style;
    return GP_OK;
}
int WIN(GdipSetPenDashArray, 12) GdipSetPenDashArray(Pen *pen, const float *dashes, int count) {
    if (!pen || !dashes || count <= 0 || count > 1 << 16) return GP_INVALID;
    float sum = 0;
    for (int i = 0; i < count; ++i) {
        if (!(dashes[i] >= 0)) return GP_INVALID;
        sum += dashes[i];
    }
    if (!(sum > 0)) return GP_INVALID;
    int status = copy_floats(&pen->dashes, dashes, count);
    if (status) return status;
    pen->dash_count = count;
    pen->dash_style = 5; // DashStyleCustom
    return GP_OK;
}
int WIN(GdipGetPenDashCount, 8) GdipGetPenDashCount(const Pen *pen, int *out) {
    if (!pen || !out) return GP_INVALID;
    *out = pen->dash_count;
    return GP_OK;
}
int WIN(GdipGetPenDashArray, 12) GdipGetPenDashArray(const Pen *pen, float *out, int count) {
    if (!pen || !out || count <= 0 || count > pen->dash_count) return GP_INVALID;
    for (int i = 0; i < count; ++i) out[i] = pen->dashes[i];
    return GP_OK;
}
int WIN(GdipSetPenCompoundArray, 12) GdipSetPenCompoundArray(Pen *pen, const float *lines, int count) {
    if (!pen || !lines || count <= 0 || count > 1 << 10 || count % 2) return GP_INVALID;
    for (int i = 0; i < count; ++i)
        if (!(lines[i] >= (i ? lines[i - 1] : 0) && lines[i] <= 1)) return GP_INVALID;
    int status = copy_floats(&pen->compound, lines, count);
    if (!status) pen->compound_count = count;
    return status;
}
int WIN(GdipGetPenCompoundCount, 8) GdipGetPenCompoundCount(const Pen *pen, int *out) {
    if (!pen || !out) return GP_INVALID;
    *out = pen->compound_count;
    return GP_OK;
}
int WIN(GdipGetPenCompoundArray, 12) GdipGetPenCompoundArray(const Pen *pen, float *out, int count) {
    if (!pen || !out || count <= 0 || count > pen->compound_count) return GP_INVALID;
    for (int i = 0; i < count; ++i) out[i] = pen->compound[i];
    return GP_OK;
}
int WIN(GdipSetPenTransform, 8) GdipSetPenTransform(Pen *pen, const Matrix *m) {
    if (!pen || !m) return GP_INVALID;
    pen->turn = *m;
    return GP_OK;
}
int WIN(GdipGetPenTransform, 8) GdipGetPenTransform(const Pen *pen, Matrix *out) {
    if (!pen || !out) return GP_INVALID;
    *out = pen->turn;
    return GP_OK;
}
int WIN(GdipResetPenTransform, 4) GdipResetPenTransform(Pen *pen) {
    if (!pen) return GP_INVALID;
    pen->turn = gp_identity();
    return GP_OK;
}
int WIN(GdipMultiplyPenTransform, 12) GdipMultiplyPenTransform(Pen *pen, const Matrix *m, int order) {
    return pen ? gp_matrix_change(&pen->turn, m, order) : GP_INVALID;
}
int WIN(GdipTranslatePenTransform, 16) GdipTranslatePenTransform(Pen *pen, float x, float y, int order) {
    Matrix m = {{1, 0, 0, 1, x, y}};
    return GdipMultiplyPenTransform(pen, &m, order);
}
int WIN(GdipScalePenTransform, 16) GdipScalePenTransform(Pen *pen, float x, float y, int order) {
    Matrix m = {{x, 0, 0, y, 0, 0}};
    return GdipMultiplyPenTransform(pen, &m, order);
}
int WIN(GdipRotatePenTransform, 12) GdipRotatePenTransform(Pen *pen, float angle, int order) {
    Matrix m = gp_rotation(angle);
    return GdipMultiplyPenTransform(pen, &m, order);
}

int WIN(GdipCreateCustomLineCap, 20)
GdipCreateCustomLineCap(const Path *fill, const Path *stroke, int base, float inset, LineCap **out) {
    if (!out || (!fill && !stroke)) return GP_INVALID;
    *out = NULL;
    LineCap *cap = malloc(sizeof *cap);
    if (!cap) return GP_NO_MEMORY;
    *cap = (LineCap){.refs = 1, .base = base, .inset = inset, .scale = 1};
    gp_path_init(&cap->fill, FILL_ALTERNATE);
    gp_path_init(&cap->stroke, FILL_ALTERNATE);
    int status = fill ? gp_path_copy(fill, &cap->fill) : GP_OK;
    if (!status && stroke) status = gp_path_copy(stroke, &cap->stroke);
    if (status) cap_release(cap);
    else *out = cap;
    return status;
}
int WIN(GdipDeleteCustomLineCap, 4) GdipDeleteCustomLineCap(LineCap *cap) {
    if (!cap) return GP_INVALID;
    cap_release(cap);
    return GP_OK;
}
int WIN(GdipCloneCustomLineCap, 8) GdipCloneCustomLineCap(const LineCap *cap, LineCap **out) {
    int status = cap ? GdipCreateCustomLineCap(&cap->fill, &cap->stroke, cap->base, cap->inset, out) : GP_INVALID;
    if (status) return status;
    LineCap *copy = *out;
    copy->start = cap->start, copy->end = cap->end, copy->join = cap->join, copy->scale = cap->scale;
    copy->arrow = cap->arrow, copy->filled = cap->filled;
    copy->height = cap->height, copy->width = cap->width, copy->middle = cap->middle;
    return GP_OK;
}
int WIN(GdipGetCustomLineCapType, 8) GdipGetCustomLineCapType(const LineCap *cap, int *out) {
    if (!cap || !out) return GP_INVALID;
    *out = cap->arrow;
    return GP_OK;
}
#define CAP_VALUE(Name, type, field) \
    int WIN(GdipSetCustomLineCap##Name, 8) GdipSetCustomLineCap##Name(LineCap *cap, type value) { \
        if (!cap) return GP_INVALID; \
        cap->field = value; \
        return GP_OK; \
    } \
    int WIN(GdipGetCustomLineCap##Name, 8) GdipGetCustomLineCap##Name(const LineCap *cap, type *out) { \
        if (!cap || !out) return GP_INVALID; \
        *out = cap->field; \
        return GP_OK; \
    }
CAP_VALUE(BaseCap, int, base)
CAP_VALUE(BaseInset, float, inset)
CAP_VALUE(StrokeJoin, int, join)
CAP_VALUE(WidthScale, float, scale)
#undef CAP_VALUE
int WIN(GdipSetCustomLineCapStrokeCaps, 12) GdipSetCustomLineCapStrokeCaps(LineCap *cap, int start, int end) {
    if (!cap) return GP_INVALID;
    cap->start = start;
    cap->end = end;
    return GP_OK;
}
int WIN(GdipGetCustomLineCapStrokeCaps, 12) GdipGetCustomLineCapStrokeCaps(const LineCap *cap, int *start, int *end) {
    if (!cap || !start || !end) return GP_INVALID;
    *start = cap->start;
    *end = cap->end;
    return GP_OK;
}
// The tip of an arrow is the end of the line, the shape lies below it.
static int arrow_shape(LineCap *cap) {
    PointF tip = {0, 0}, left = {-cap->width / 2, -cap->height}, right = {cap->width / 2, -cap->height};
    PointF middle = {0, cap->middle - cap->height};
    gp_path_free(&cap->fill);
    gp_path_free(&cap->stroke);
    cap->inset = cap->filled ? cap->height - cap->middle : 0;
    if (cap->filled) return gp_path_closed(&cap->fill, (PointF[]){tip, left, middle, right}, 4, PT_LINE);
    return gp_path_segment(&cap->stroke, (PointF[]){left, tip, right}, 3, PT_LINE);
}
int WIN(GdipCreateAdjustableArrowCap, 16)
GdipCreateAdjustableArrowCap(float height, float width, int filled, LineCap **out) {
    Path none;
    gp_path_init(&none, FILL_ALTERNATE);
    int status = GdipCreateCustomLineCap(&none, NULL, CAP_TRIANGLE, 0, out);
    if (status) return status;
    LineCap *cap = *out;
    cap->arrow = 1, cap->filled = !!filled, cap->height = height, cap->width = width;
    status = arrow_shape(cap);
    if (status) {
        cap_release(cap);
        *out = NULL;
    }
    return status;
}
#define ARROW_VALUE(Name, type, field) \
    int WIN(GdipSetAdjustableArrowCap##Name, 8) GdipSetAdjustableArrowCap##Name(LineCap *cap, type value) { \
        if (!cap || !cap->arrow) return GP_INVALID; \
        cap->field = value; \
        return arrow_shape(cap); \
    } \
    int WIN(GdipGetAdjustableArrowCap##Name, 8) GdipGetAdjustableArrowCap##Name(const LineCap *cap, type *out) { \
        if (!cap || !cap->arrow || !out) return GP_INVALID; \
        *out = cap->field; \
        return GP_OK; \
    }
ARROW_VALUE(Height, float, height)
ARROW_VALUE(Width, float, width)
ARROW_VALUE(MiddleInset, float, middle)
ARROW_VALUE(FillState, int, filled)
#undef ARROW_VALUE

static int append(Path *to, Path *from) {
    int status = GP_OK;
    for (int i = 0; i < from->count && !status; ++i) status = gp_path_add(to, from->points[i], from->types[i]);
    gp_path_free(from);
    return status;
}
// Puts a shape at one end of each open figure, with its y axis along the line.
static int put_shape(const LineCap *cap, const Path *flat, int at_end, float width, Path *out) {
    int status = GP_OK;
    float k = width * cap->scale;
    for (int first = 0; first < flat->count && !status;) {
        int next = first + 1;
        while (next < flat->count && (flat->types[next] & PT_KIND) != PT_START) ++next;
        int tip = at_end ? next - 1 : first, step = at_end ? -1 : 1, from = tip + step;
        while (from >= first && from < next && flat->points[from].x == flat->points[tip].x && flat->points[from].y == flat->points[tip].y)
            from += step;
        if (from >= first && from < next && !(flat->types[next - 1] & PT_CLOSE)) {
            PointF a = flat->points[from], b = flat->points[tip];
            double x = (double)b.x - a.x, y = (double)b.y - a.y, length = sqrt(x * x + y * y);
            float c = (float)(x / length) * k, s = (float)(y / length) * k;
            Matrix m = {{s, -c, c, s, b.x, b.y}};
            Path part, line;
            status = gp_path_flatten(&cap->fill, &m, .25f, &part);
            if (!status) {
                // The other pieces turn one way. Turn this one likewise.
                double area = 0;
                for (int i = 0; i < part.count; ++i) {
                    PointF p = part.points[i], q = part.points[(i + 1) % part.count];
                    area += (double)p.x * q.y - (double)q.x * p.y;
                    if (i + 1 == part.count) part.types[i] |= PT_CLOSE;
                }
                for (int i = 0, j = part.count - 1; area < 0 && i < j; ++i, --j) {
                    PointF swap = part.points[i];
                    part.points[i] = part.points[j], part.points[j] = swap;
                }
                status = append(out, &part);
            }
            if (!status && cap->stroke.count) {
                status = gp_path_flatten(&cap->stroke, &m, .25f, &part);
                Stroke pen = {.width = width, .miter = 10, .start = cap->start, .end = cap->end, .join = cap->join};
                if (!status) status = gp_stroke(&part, &pen, &line);
                gp_path_free(&part);
                if (!status) status = append(out, &line);
            }
        }
        first = next;
    }
    return status;
}
// Lines are widened before the world turns or stretches them, but the curves
// have to be fine enough for the result.
int gp_pen_outline(const Pen *pen, const Path *path, const Matrix *world, float unit_scale, float tolerance, Path *out) {
    float grow = gp_scale_of(world), width = pen->width * (pen->unit > UNIT_DISPLAY ? unit_scale : 1);
    if (pen->unit > UNIT_DISPLAY && grow > 0) width /= grow; // a unit of the device
    if (grow > 0 && width * grow < 1) width = 1 / grow;    // at least one pixel
    Path flat;
    gp_path_init(out, FILL_WINDING);
    int status = gp_path_flatten(path, NULL, grow > 0 ? tolerance / grow : tolerance, &flat);
    if (status) return status;
    Matrix turn = pen->turn, back = turn;
    int turned = !gp_is_identity(&turn) && gp_invert(&back);
    if (turned) gp_path_transform(&flat, &back);
    Stroke stroke = {.width = width, .miter = pen->miter, .dash_offset = pen->offset, .dash_cap = pen->dash_cap, .join = pen->join,
                     .start = pen->start_shape ? CAP_FLAT : pen->start, .end = pen->end_shape ? CAP_FLAT : pen->end,
                     .dashes = pen->dashes, .dash_count = pen->dash_style ? pen->dash_count : 0};
    status = gp_stroke(&flat, &stroke, out);
    if (!status && pen->start_shape) status = put_shape(pen->start_shape, &flat, 0, width, out);
    if (!status && pen->end_shape) status = put_shape(pen->end_shape, &flat, 1, width, out);
    gp_path_free(&flat);
    if (status) {
        gp_path_free(out);
        return status;
    }
    Matrix m = turned ? gp_multiply(&turn, world) : *world;
    gp_path_transform(out, &m);
    return GP_OK;
}
