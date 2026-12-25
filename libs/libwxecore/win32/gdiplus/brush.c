// SPDX-License-Identifier: MIT
// Solid, hatch and texture brushes, and what all kinds of brushes share.
#include "objects.h"
#include "brush.h"

static int copy_blend(const Blend *from, int bytes, Blend *to) {
    *to = (Blend){0};
    return from->count ? gp_blend_set(to, from->values, from->places, from->count, bytes) : GP_OK;
}
static u32 *copy_colors(const u32 *from, size_t count) {
    u32 *out = malloc(count * sizeof *out);
    for (size_t i = 0; out && i < count; ++i) out[i] = from[i];
    return out;
}
int gp_brush_new(int kind, Brush **out) {
    if (!out) return GP_INVALID;
    *out = NULL;
    if (!gdip_active()) return 18;
    Brush *b = malloc(sizeof *b);
    if (!b) return GP_NO_MEMORY;
    *b = (Brush){.kind = kind, .turn = gp_identity()};
    gp_path_init(&b->path, FILL_ALTERNATE);
    *out = b;
    return GP_OK;
}
void gp_brush_free(Brush *b) {
    if (!b) return;
    gp_blend_free(&b->blend);
    gp_blend_free(&b->preset);
    if (b->pixels) free(b->pixels);
    if (b->around) free(b->around);
    gp_path_free(&b->path);
    free(b);
}
int gp_brush_copy(const Brush *from, Brush **out) {
    if (!from || !out) return GP_INVALID;
    *out = NULL;
    Brush *b = malloc(sizeof *b);
    if (!b) return GP_NO_MEMORY;
    *b = *from;
    b->blend = b->preset = (Blend){0};
    b->pixels = b->around = NULL;
    gp_path_init(&b->path, FILL_ALTERNATE);
    int status = copy_blend(&from->blend, 4, &b->blend);
    if (!status) status = copy_blend(&from->preset, 4, &b->preset);
    if (!status && from->path.count) status = gp_path_copy(&from->path, &b->path);
    if (!status && from->pixels && !(b->pixels = copy_colors(from->pixels, (size_t)b->width * (size_t)b->height))) status = GP_NO_MEMORY;
    if (!status && from->around && !(b->around = copy_colors(from->around, (size_t)b->around_count))) status = GP_NO_MEMORY;
    if (status) gp_brush_free(b);
    else *out = b;
    return status;
}
int WIN(GdipCreateSolidFill, 8) GdipCreateSolidFill(u32 color, Brush **out) {
    int status = gp_brush_new(BRUSH_SOLID, out);
    if (!status) (*out)->argb = color;
    return status;
}
int WIN(GdipCloneBrush, 8) GdipCloneBrush(const Brush *brush, Brush **out) { return gp_brush_copy(brush, out); }
int WIN(GdipDeleteBrush, 4) GdipDeleteBrush(Brush *brush) {
    if (!brush) return GP_INVALID;
    gp_brush_free(brush);
    return GP_OK;
}
int WIN(GdipGetBrushType, 8) GdipGetBrushType(const Brush *b, int *out) {
    if (!b || !out) return GP_INVALID;
    *out = b->kind;
    return GP_OK;
}
int WIN(GdipSetSolidFillColor, 8) GdipSetSolidFillColor(Brush *b, u32 color) {
    if (!b || b->kind != BRUSH_SOLID) return GP_INVALID;
    b->argb = color;
    return GP_OK;
}
int WIN(GdipGetSolidFillColor, 8) GdipGetSolidFillColor(const Brush *b, u32 *out) {
    if (!b || !out || b->kind != BRUSH_SOLID) return GP_INVALID;
    *out = b->argb;
    return GP_OK;
}

// One byte for each row of 8 pixels, the highest bit is on the left.
static const u8 hatches[53][8] = {
    {255, 0, 0, 0, 0, 0, 0, 0},                       // Horizontal
    {128, 128, 128, 128, 128, 128, 128, 128},         // Vertical
    {128, 64, 32, 16, 8, 4, 2, 1},                    // ForwardDiagonal
    {1, 2, 4, 8, 16, 32, 64, 128},                    // BackwardDiagonal
    {255, 128, 128, 128, 128, 128, 128, 128},         // Cross
    {129, 66, 36, 24, 24, 36, 66, 129},               // DiagonalCross
    {128, 0, 0, 0, 8, 0, 0, 0},                       // 05Percent
    {128, 0, 8, 0, 128, 0, 8, 0},                     // 10Percent
    {136, 0, 34, 0, 136, 0, 34, 0},                   // 20Percent
    {136, 34, 136, 34, 136, 34, 136, 34},             // 25Percent
    {170, 68, 170, 17, 170, 68, 170, 17},             // 30Percent
    {170, 85, 170, 81, 170, 85, 170, 21},             // 40Percent
    {170, 85, 170, 85, 170, 85, 170, 85},             // 50Percent
    {238, 85, 187, 85, 238, 85, 187, 85},             // 60Percent
    {119, 221, 119, 221, 119, 221, 119, 221},         // 70Percent
    {119, 255, 221, 255, 119, 255, 221, 255},         // 75Percent
    {239, 255, 254, 255, 239, 255, 254, 255},         // 80Percent
    {127, 255, 255, 255, 247, 255, 255, 255},         // 90Percent
    {136, 68, 34, 17, 136, 68, 34, 17},               // LightDownwardDiagonal
    {17, 34, 68, 136, 17, 34, 68, 136},               // LightUpwardDiagonal
    {204, 102, 51, 153, 204, 102, 51, 153},           // DarkDownwardDiagonal
    {51, 102, 204, 153, 51, 102, 204, 153},           // DarkUpwardDiagonal
    {193, 224, 112, 56, 28, 14, 7, 131},              // WideDownwardDiagonal
    {131, 7, 14, 28, 56, 112, 224, 193},              // WideUpwardDiagonal
    {136, 136, 136, 136, 136, 136, 136, 136},         // LightVertical
    {255, 0, 0, 0, 255, 0, 0, 0},                     // LightHorizontal
    {85, 85, 85, 85, 85, 85, 85, 85},                 // NarrowVertical
    {255, 0, 255, 0, 255, 0, 255, 0},                 // NarrowHorizontal
    {204, 204, 204, 204, 204, 204, 204, 204},         // DarkVertical
    {255, 255, 0, 0, 255, 255, 0, 0},                 // DarkHorizontal
    {0, 0, 136, 68, 34, 17, 0, 0},                    // DashedDownwardDiagonal
    {0, 0, 17, 34, 68, 136, 0, 0},                    // DashedUpwardDiagonal
    {240, 0, 0, 0, 15, 0, 0, 0},                      // DashedHorizontal
    {128, 128, 128, 128, 8, 8, 8, 8},                 // DashedVertical
    {128, 16, 2, 64, 8, 1, 32, 4},                    // SmallConfetti
    {177, 48, 3, 27, 216, 192, 12, 141},              // LargeConfetti
    {129, 66, 36, 24, 129, 66, 36, 24},               // ZigZag
    {0, 24, 37, 192, 0, 24, 37, 192},                 // Wave
    {1, 2, 4, 8, 24, 36, 66, 129},                    // DiagonalBrick
    {255, 128, 128, 128, 255, 8, 8, 8},               // HorizontalBrick
    {136, 84, 34, 69, 136, 21, 34, 81},               // Weave
    {170, 85, 170, 85, 240, 240, 240, 240},           // Plaid
    {0, 16, 8, 16, 0, 128, 1, 128},                   // Divot
    {170, 0, 128, 0, 128, 0, 128, 0},                 // DottedGrid
    {128, 0, 34, 0, 8, 0, 34, 0},                     // DottedDiamond
    {3, 132, 72, 48, 12, 2, 1, 1},                    // Shingle
    {255, 102, 255, 153, 255, 102, 255, 153},         // Trellis
    {119, 137, 143, 143, 119, 152, 248, 248},         // Sphere
    {255, 136, 136, 136, 255, 136, 136, 136},         // SmallGrid
    {153, 102, 102, 153, 153, 102, 102, 153},         // SmallCheckerBoard
    {240, 240, 240, 240, 15, 15, 15, 15},             // LargeCheckerBoard
    {130, 68, 40, 16, 40, 68, 130, 1},                // OutlinedDiamond
    {16, 56, 124, 254, 124, 56, 16, 0},               // SolidDiamond
};
int WIN(GdipCreateHatchBrush, 16) GdipCreateHatchBrush(int style, u32 lines, u32 ground, Brush **out) {
    if (style < 0 || style >= 53) return GP_INVALID;
    int status = gp_brush_new(BRUSH_HATCH, out);
    if (!status) (*out)->style = style, (*out)->argb = lines, (*out)->back = ground;
    return status;
}
#define HATCH_VALUE(Name, type, field) \
    int WIN(GdipGetHatch##Name, 8) GdipGetHatch##Name(const Brush *b, type *out) { \
        if (!b || !out || b->kind != BRUSH_HATCH) return GP_INVALID; \
        *out = b->field; \
        return GP_OK; \
    }
HATCH_VALUE(Style, int, style)
HATCH_VALUE(ForegroundColor, u32, argb)
HATCH_VALUE(BackgroundColor, u32, back)

int gp_texture(const u32 *pixels, int width, int height, int pitch, int opaque, int wrap, Brush **out) {
    if (!pixels || width <= 0 || height <= 0 || wrap < 0 || wrap > WRAP_CLAMP) return GP_INVALID;
    int status = gp_brush_new(BRUSH_TEXTURE, out);
    if (status) return status;
    Brush *b = *out;
    b->wrap = wrap, b->width = width, b->height = height;
    b->pixels = malloc((size_t)width * (size_t)height * 4);
    if (!b->pixels) {
        gp_brush_free(b);
        *out = NULL;
        return GP_NO_MEMORY;
    }
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x)
            b->pixels[(size_t)y * (size_t)width + (size_t)x] = pixels[(ptrdiff_t)y * pitch + x] | (opaque ? 0xff000000u : 0);
    return GP_OK;
}
GP_BRUSH_TRANSFORM(Texture, BRUSH_TEXTURE)
GP_BRUSH_VALUE(TextureWrapMode, int, wrap, BRUSH_TEXTURE, value >= 0 && value <= WRAP_CLAMP)

// Folds a place into the tile from 0 to `size`, -1 if nothing is there.
float gp_wrap(float v, float size, int mirrored) {
    float turns = gp_floor(v / size), rest = v - turns * size;
    if (rest < 0 || rest >= size) rest = 0;
    float half = turns / 2;
    return mirrored && gp_floor(half) != half ? size - rest : rest;
}
int gp_paint_begin(Paint *p, const Brush *b, const Matrix *world, PointF origin) {
    *p = (Paint){.brush = b, .origin = origin, .back = gp_multiply(&b->turn, world)};
    gp_path_init(&p->outline, FILL_ALTERNATE);
    if (b->kind == BRUSH_SOLID || b->kind == BRUSH_HATCH) return GP_OK;
    if (!gp_invert(&p->back)) p->back = (Matrix){{0, 0, 0, 0, 0, 0}};
    if (b->kind == BRUSH_LINE) gp_line_begin(p);
    return b->kind == BRUSH_PATH ? gp_path_flatten(&b->path, NULL, .25f, &p->outline) : GP_OK;
}
void gp_paint_end(Paint *p) { gp_path_free(&p->outline); }
u32 gp_paint_at(const Paint *p, float x, float y) {
    const Brush *b = p->brush;
    if (b->kind == BRUSH_SOLID) return b->argb;
    if (b->kind == BRUSH_HATCH) {
        int i = (int)gp_floor(x - p->origin.x) & 7, k = (int)gp_floor(y - p->origin.y) & 7;
        return hatches[b->style][k] >> (7 - i) & 1 ? b->argb : b->back;
    }
    PointF q = gp_apply(&p->back, (PointF){x, y});
    if (b->kind == BRUSH_LINE) return gp_line_at(p, q);
    if (b->kind == BRUSH_PATH) return gp_shape_at(p, q);
    float w = (float)b->width, h = (float)b->height;
    if (b->wrap == WRAP_CLAMP) {
        if (!(q.x >= 0 && q.y >= 0 && q.x < w && q.y < h)) return 0;
    } else {
        q.x = gp_wrap(q.x, w, b->wrap & WRAP_FLIP_X);
        q.y = gp_wrap(q.y, h, b->wrap & WRAP_FLIP_Y);
    }
    int i = (int)q.x, k = (int)q.y;
    if (i >= b->width) i = b->width - 1;
    if (k >= b->height) k = b->height - 1;
    return b->pixels[(size_t)k * (size_t)b->width + (size_t)i];
}
