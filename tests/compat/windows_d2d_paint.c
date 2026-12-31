// SPDX-License-Identifier: MIT
// Primitive blends, stroke styles, layers, and built-in and application
// effects of Direct2D, checked by the pixels that they leave in a texture.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
typedef struct Object { void **v; } Object;
IMPORT void ExitProcess(unsigned);
IMPORT unsigned D3D11CreateDevice(void *, unsigned, void *, unsigned, const unsigned *, unsigned, unsigned,
                                  Object **, unsigned *, Object **);
IMPORT unsigned D2D1CreateFactory(unsigned, const void *, const void *, Object **);
int _fltused;
#define FN(o, slot, result, ...) ((result (*)(Object *, ##__VA_ARGS__))(o)->v[slot])
#define DROP(o) FN(o, 2, unsigned)(o)
#define CHECK(code, ok) do { if (!(ok)) return code; } while (0)
enum { SIDE = 32 };
typedef struct { unsigned start, end, dash_cap, join; float miter; unsigned dash; float offset; unsigned transform; } Stroke;
typedef struct { float x, y; } Point;

static Object *device, *immediate, *factory, *context, *texture, *staging;
static unsigned pixels[SIDE][SIDE];

static int setup(void) {
    static const unsigned factory1[] = {0xbb12d362,0x4b9adaee,0xba141daa,0x1ffa1c40};
    static const unsigned dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    static const unsigned surface[] = {0xcafcb56c,0x48896ac3,0x239e47bf,0xec60d2bb};
    unsigned desc[11] = {SIDE, SIDE, 1, 1, 87, 1, 0, 0, 0x28, 0, 0};
    Object *adapter, *d2d, *image, *target;
    CHECK(1, !D3D11CreateDevice(0, 1, 0, 0x20, 0, 0, 7, &device, 0, &immediate) ||
             !D3D11CreateDevice(0, 5, 0, 0x20, 0, 0, 7, &device, 0, &immediate));
    CHECK(2, !D2D1CreateFactory(0, factory1, 0, &factory));
    CHECK(3, !FN(device, 0, unsigned, const void *, Object **)(device, dxgi, &adapter));
    CHECK(4, !FN(factory, 17, unsigned, Object *, Object **)(factory, adapter, &d2d));
    CHECK(5, !FN(d2d, 4, unsigned, unsigned, Object **)(d2d, 0, &context));
    unsigned (*make)(Object *, const unsigned *, void *, Object **) =
        FN(device, 5, unsigned, const unsigned *, void *, Object **);
    CHECK(6, !make(device, desc, 0, &texture) &&
             !FN(texture, 0, unsigned, const void *, Object **)(texture, surface, &image));
    CHECK(7, !FN(context, 62, unsigned, Object *, void *, Object **)(context, image, 0, &target));
    FN(context, 74, void, Object *)(context, target);
    DROP(target);
    DROP(image);
    DROP(d2d);
    DROP(adapter);
    desc[7] = 3;
    desc[8] = 0;
    desc[9] = 0x20000;
    CHECK(8, !make(device, desc, 0, &staging));
    return 0;
}
static void begin(float r, float g, float b, float a) {
    float color[] = {r, g, b, a};
    FN(context, 48, void)(context);
    FN(context, 47, void, const float *)(context, color);
}
static unsigned end(void) {
    struct { unsigned char *data; unsigned pitch, depth; } map;
    unsigned hr = FN(context, 49, unsigned, void *, void *)(context, 0, 0);
    if (hr) return hr;
    FN(immediate, 47, void, Object *, Object *)(immediate, staging, texture);
    hr = FN(immediate, 14, unsigned, Object *, unsigned, unsigned, unsigned, void *)(immediate, staging, 0, 1, 0, &map);
    if (hr) return hr;
    for (unsigned y = 0; y < SIDE; ++y)
        for (unsigned x = 0; x < SIDE; ++x) pixels[y][x] = ((unsigned *)(map.data + y*map.pitch))[x];
    FN(immediate, 15, void, Object *, unsigned)(immediate, staging, 0);
    return 0;
}
static Object *solid(float r, float g, float b, float a) {
    float color[] = {r, g, b, a};
    Object *brush = 0;
    FN(context, 8, unsigned, const float *, void *, Object **)(context, color, 0, &brush);
    return brush;
}
static void fill(float l, float t, float r, float b, Object *brush) {
    float box[] = {l, t, r, b};
    FN(context, 17, void, const float *, Object *)(context, box, brush);
}
static uint64_t point(float x, float y) {
    union { Point p; uint64_t bits; } u = {{x, y}};
    return u.bits;
}
static void line(float x, float y, float x2, float y2, Object *brush, float width, Object *style) {
    FN(context, 15, void, uint64_t, uint64_t, Object *, float, Object *)
        (context, point(x, y), point(x2, y2), brush, width, style);
}
static void blend(unsigned mode) { FN(context, 78, void, unsigned)(context, mode); }
static int near(unsigned a, unsigned b) {
    for (unsigned s = 0; s < 32; s += 8) {
        int d = (int)(a >> s & 255) - (int)(b >> s & 255);
        if (d < -1 || d > 1) return 0;
    }
    return 1;
}
static void transform(float scale, float x, float y) {
    float m[] = {scale, 0, 0, scale, x, y};
    FN(context, 30, void, const float *)(context, m);
}

static int blends(void) {
    Object *brush = solid(.2f, .4f, .8f, .5f), *state;
    // Premultiplied: a 0x80, r 0x1a, g 0x33, b 0x66 over a 0xff, r 0x99, g 0x33, b 0.
    static const unsigned expected[] = {0xff664c66, 0x801a3366, 0xff993300, 0xffb36666, 0xff993366};
    for (unsigned mode = 0; mode < 5; ++mode) {
        begin(.6f, .2f, 0, 1);
        blend(mode);
        CHECK(20, FN(context, 79, unsigned)(context) == mode);
        fill(4, 4, 12, 12, brush);
        // Half of this row of pixels is covered.
        fill(16, 4, 24, 4.5f, brush);
        blend(0);
        CHECK(21, !end());
        CHECK(22 + mode, near(pixels[8][8], expected[mode]) && pixels[8][14] == 0xff993300);
        if (mode == 1) CHECK(27, near(pixels[4][20], 0xc05a3333));
        if (mode == 3) CHECK(28, near(pixels[4][20], 0xffa64d33));
    }
    // A drawing state keeps the blend.
    CHECK(29, !FN(factory, 20, unsigned, void *, void *, Object **)(factory, 0, 0, &state));
    blend(3);
    FN(context, 43, void, Object *)(context, state);
    blend(0);
    FN(context, 44, void, Object *)(context, state);
    CHECK(30, FN(context, 79, unsigned)(context) == 3);
    blend(0);
    DROP(state);
    DROP(brush);
    return 0;
}

static Object *pen(Stroke s, const float *dashes, unsigned count) {
    Object *style = 0;
    return FN(factory, 18, unsigned, const Stroke *, const float *, unsigned, Object **)
        (factory, &s, dashes, count, &style) ? 0 : style;
}
static int row_is(unsigned y, unsigned from, unsigned to) {
    for (unsigned x = 0; x < SIDE; ++x)
        if ((pixels[y][x] != 0) != (x >= from && x < to)) return 0;
    return 1;
}
static Object *corner(void) {
    Object *path, *sink;
    if (FN(factory, 10, unsigned, Object **)(factory, &path) || FN(path, 17, unsigned, Object **)(path, &sink)) return 0;
    FN(sink, 5, void, uint64_t, unsigned)(sink, point(8, 24), 1);
    FN(sink, 10, void, uint64_t)(sink, point(8, 8));
    FN(sink, 10, void, uint64_t)(sink, point(24, 8));
    FN(sink, 8, void, unsigned)(sink, 0);
    if (FN(sink, 9, unsigned)(sink)) return 0;
    DROP(sink);
    return path;
}
static int strokes(void) {
    static const float custom[] = {1, 2, 3}, negative[] = {1, -1};
    Object *brush = solid(1, 0, 0, 1), *s, *wrong = (Object *)1;
    Stroke basic = {.miter = 10, .dash = 5, .offset = .5f};
    CHECK(40, FN(factory, 11, unsigned, const Stroke *, const float *, unsigned, Object **)
                  (factory, &basic, 0, 0, &wrong) == 0x80070057 && !wrong);
    CHECK(41, !pen(basic, negative, 2) && !pen((Stroke){.miter = 10, .dash = 1}, custom, 3) &&
              !pen((Stroke){.start = 4}, 0, 0));
    s = pen((Stroke){1, 2, 3, 1, 4, 5, .5f, 1}, custom, 3);
    CHECK(42, s && FN(s, 4, unsigned)(s) == 1 && FN(s, 5, unsigned)(s) == 2 && FN(s, 6, unsigned)(s) == 3 &&
              FN(s, 7, float)(s) == 4 && FN(s, 8, unsigned)(s) == 1 && FN(s, 9, float)(s) == .5f &&
              FN(s, 10, unsigned)(s) == 5 && FN(s, 11, unsigned)(s) == 3 && FN(s, 13, unsigned)(s) == 1);
    float copy[4] = {9, 9, 9, 9};
    FN(s, 12, void, float *, unsigned)(s, copy, 4);
    CHECK(43, copy[0] == 1 && copy[2] == 3 && !copy[3] && !DROP(s));

    // Dashes of twice the width, moved by one width.
    begin(0, 0, 0, 0);
    s = pen((Stroke){.miter = 10, .dash = 1}, 0, 0);
    line(0, 4, 32, 4, brush, 2, s);
    DROP(s);
    s = pen((Stroke){.miter = 10, .dash = 1, .offset = 1}, 0, 0);
    line(0, 10, 32, 10, brush, 2, s);
    DROP(s);
    // Square caps extend a line by half its width, flat ones do not.
    s = pen((Stroke){.start = 1, .miter = 10}, 0, 0);
    line(8, 18, 16, 18, brush, 4, s);
    DROP(s);
    // A dot has no length. Only its square caps are visible.
    s = pen((Stroke){.start = 1, .end = 1, .dash_cap = 1, .miter = 10, .dash = 2}, 0, 0);
    line(8, 26, 25, 26, brush, 4, s);
    DROP(s);
    CHECK(44, !end());
    for (unsigned x = 0; x < SIDE; ++x) {
        CHECK(45, (pixels[4][x] != 0) == (x % 8 < 4));
        CHECK(46, (pixels[10][x] != 0) == ((x + 2) % 8 < 4));
        CHECK(47, (pixels[26][x] != 0) == ((x >= 6 && x < 10) || (x >= 14 && x < 18) || (x >= 22 && x < 26)));
    }
    CHECK(48, row_is(18, 6, 16) && row_is(2, 0, 0));

    // The kinds of corners differ in the outermost pixel.
    Object *path = corner(), *half = solid(1, 0, 0, .5f);
    CHECK(49, path);
    for (unsigned join = 0; join < 4; ++join) {
        s = pen((Stroke){.join = join, .miter = join == 3 ? 1 : 10}, 0, 0);
        begin(0, 0, 0, 0);
        FN(context, 22, void, Object *, Object *, float, Object *)(context, path, half, 8, s);
        CHECK(50, !end());
        CHECK(51 + join, (pixels[4][4] != 0) == (join == 0) && pixels[5][8] == 0x80800000);
        // Overlapping parts of one stroke are painted once.
        CHECK(55, pixels[9][9] == 0x80800000 && pixels[20][8] == 0x80800000 && !pixels[20][13]);
        CHECK(56, join == 2 ? pixels[6][6] != 0 : 1);
        DROP(s);
    }
    int hit = 9;
    float box[4];
    s = pen((Stroke){.start = 1, .end = 1, .miter = 10}, 0, 0);
    CHECK(57, !FN(path, 6, unsigned, uint64_t, float, Object *, const void *, float, int *)
                  (path, point(26, 8), 8, s, 0, .25f, &hit) && hit == 1);
    CHECK(58, !FN(path, 6, unsigned, uint64_t, float, Object *, const void *, float, int *)
                  (path, point(26, 8), 8, 0, 0, .25f, &hit) && !hit);
    CHECK(59, !FN(path, 5, unsigned, float, Object *, const void *, float, float *)(path, 8, s, 0, .25f, box) &&
              box[0] == 4 && box[1] == 4 && box[2] == 28 && box[3] == 28);
    DROP(s);
    DROP(path);

    // A hairline stays one pixel wide, a fixed pen ignores the transform.
    begin(0, 0, 0, 0);
    transform(4, 0, 0);
    s = pen((Stroke){.miter = 10, .transform = 2}, 0, 0);
    line(0, 1.125f, 8, 1.125f, brush, 3, s);
    DROP(s);
    s = pen((Stroke){.miter = 10, .transform = 1}, 0, 0);
    line(0, 4, 8, 4, brush, 2, s);
    DROP(s);
    line(0, 6.5f, 8, 6.5f, brush, 1, 0);
    transform(1, 0, 0);
    CHECK(60, !end());
    unsigned rows = 0;
    for (unsigned y = 0; y < SIDE; ++y) rows |= (unsigned)(pixels[y][16] != 0) << y;
    CHECK(61, rows == (1u << 4 | 3u << 15 | 15u << 24));
    DROP(half);
    DROP(brush);
    return 0;
}

static Object *effect(const unsigned *id, Object *input) {
    Object *fx = 0;
    if (FN(context, 63, unsigned, const void *, Object **)(context, id, &fx)) return 0;
    FN(fx, 14, void, unsigned, Object *, int)(fx, 0, input, 1);
    return fx;
}
static int set(Object *fx, unsigned index, const void *value, unsigned size) {
    return !FN(fx, 9, unsigned, unsigned, unsigned, const void *, unsigned)(fx, index, 0, value, size);
}
static Object *output(Object *fx) {
    Object *image;
    FN(fx, 18, void, Object **)(fx, &image);
    return image;
}
static void draw(Object *image, float x, float y) {
    float offset[] = {x, y};
    FN(context, 83, void, Object *, const float *, const float *, unsigned, unsigned)(context, image, offset, 0, 1, 0);
}
static int effects(void) {
    static const unsigned affine[] = {0x6aa97485,0x4cfc6354,0xa7e48c90,0x6cc9624f};
    static const unsigned blur[] = {0x1feb6d69,0x4ac92fe6,0x7f1d588c,0xa5a6e793};
    static const unsigned shadow[] = {0xc67ea361,0x4e691863,0x5d69db89,0x6b5b9a3e};
    static const unsigned props[8] = {87, 1, 0x42c00000, 0x42c00000, 0, 0, 0, 0};
    static const float move[] = {1, 0, 0, 1, 3, 5}, one = 1, zero = 0, green[] = {0, 1, 0, .5f};
    static unsigned data[64];
    for (unsigned i = 0; i < 64; ++i) data[i] = 0xffff0000;
    union { unsigned v[2]; uint64_t bits; } size = {{8, 8}};
    Object *image, *fx, *fx2, *out, *out2;
    float box[4];
    CHECK(70, !FN(context, 57, unsigned, uint64_t, const void *, unsigned, const void *, Object **)
                  (context, size.bits, data, 32, props, &image));
    // The shadow lies around the origin and takes only the shape.
    fx = effect(shadow, image);
    CHECK(71, fx && FN(fx, 3, unsigned)(fx) == 3 && set(fx, 0, &one, 4) && set(fx, 1, green, 16));
    out = output(fx);
    CHECK(72, !FN(context, 70, unsigned, Object *, float *)(context, out, box) &&
              box[0] == -3 && box[1] == -3 && box[2] == 11 && box[3] == 11);
    begin(0, 0, 0, 0);
    draw(out, 12, 12);
    CHECK(73, !end());
    CHECK(74, near(pixels[16][16], 0x80008000) && !pixels[16][8] && !pixels[16][23]);
    unsigned edge = pixels[16][12] >> 24, outside = pixels[16][11] >> 24;
    CHECK(75, edge > 80 && edge < 95 && outside > 33 && outside < 48 && pixels[16][19] == pixels[16][12] &&
              pixels[12][16] == pixels[16][12] && !(pixels[16][12] & 0xff00ff));
    // An affine transform moves the shadow; its own offset adds to it.
    fx2 = effect(affine, out);
    CHECK(76, fx2 && set(fx2, 2, move, 24));
    out2 = output(fx2);
    unsigned before = pixels[13][11];
    begin(0, 0, 0, 0);
    draw(out2, 12, 12);
    CHECK(77, !end());
    CHECK(78, pixels[18][14] == before && !pixels[16][11]);
    DROP(out2);
    DROP(fx2);
    CHECK(79, set(fx, 0, &zero, 4));
    begin(0, 0, 0, 0);
    draw(out, 12, 12);
    CHECK(80, !end());
    CHECK(81, near(pixels[12][12], 0x80008000) && !pixels[11][12] && row_is(15, 12, 20));
    DROP(out);
    DROP(fx);
    // An atlas passes only its rectangle, moved to the origin.
    static const unsigned atlas[] = {0x913e2be4,0x4fe2fdcf,0x5424f0a5,0x08f44ff1};
    static const float tile[] = {4, 2, 7, 4};
    fx = effect(atlas, image);
    out = output(fx);
    CHECK(85, fx && !FN(context, 70, unsigned, Object *, float *)(context, out, box) &&
              !box[0] && !box[1] && box[2] == 8 && box[3] == 8);
    CHECK(86, set(fx, 0, tile, 16) && !FN(context, 70, unsigned, Object *, float *)(context, out, box) &&
              !box[0] && !box[1] && box[2] == 3 && box[3] == 2);
    begin(0, 0, 0, 0);
    draw(out, 10, 10);
    CHECK(87, !end());
    CHECK(88, pixels[10][10] == 0xffff0000 && pixels[11][12] == 0xffff0000 && !pixels[12][10] && !pixels[10][13] && !pixels[9][10]);
    DROP(out);
    DROP(fx);
    // A hard border keeps both the size and a uniform color.
    unsigned hard = 1;
    fx = effect(blur, image);
    CHECK(82, fx && set(fx, 2, &hard, 4));
    out = output(fx);
    begin(0, 0, 0, 0);
    draw(out, 4, 4);
    CHECK(83, !end());
    CHECK(84, row_is(8, 4, 12) && near(pixels[4][4], 0xffff0000) && !pixels[3][8]);
    DROP(out);
    DROP(fx);
    DROP(image);
    return 0;
}

typedef struct {
    float content[4];
    Object *mask;
    unsigned aa;
    float matrix[6], opacity;
    Object *brush;
    unsigned options;
} Layer;
static int layers(void) {
    static const Layer plain = {{-3e38f, -3e38f, 3e38f, 3e38f}, 0, 0, {1, 0, 0, 1, 0, 0}, 1, 0, 0};
    Object *red = solid(1, 0, 0, 1), *blue = solid(0, 0, 1, 1), *veil = solid(0, 0, 0, .5f), *layer, *box;
    void (*push)(Object *, const Layer *, Object *) = FN(context, 40, void, const Layer *, Object *);
    void (*push1)(Object *, const Layer *, Object *) = FN(context, 86, void, const Layer *, Object *);
    void (*pop)(Object *) = FN(context, 41, void);
    float size[] = {16, 8}, rect[] = {2, 2, 10, 10}, got[2];
    CHECK(90, !FN(context, 13, unsigned, const float *, Object **)(context, size, &layer));
    FN(layer, 4, void *, float *)(layer, got);
    CHECK(91, got[0] == 16 && got[1] == 8);
    CHECK(92, !FN(factory, 5, unsigned, const float *, Object **)(factory, rect, &box));

    // Two overlapping shapes fade as one.
    Layer d = plain;
    d.opacity = .5f;
    begin(0, 0, 0, 1);
    push(context, &d, layer);
    fill(4, 4, 12, 12, red);
    fill(8, 8, 16, 16, blue);
    pop(context);
    CHECK(93, !end());
    CHECK(94, near(pixels[5][5], 0xff800000) && near(pixels[10][10], 0xff000080) && pixels[20][20] == 0xff000000);

    // The mask has its own transform on top of the world transform, and it
    // is no longer needed after the push. The brush adds its alpha.
    d = plain;
    d.mask = box;
    d.matrix[4] = 4;
    d.brush = veil;
    begin(0, 0, 0, 0);
    transform(1, 0, 8);
    push(context, &d, 0);
    CHECK(95, !DROP(box) && !DROP(veil));
    transform(1, 0, 0);
    fill(0, 0, 32, 32, red);
    pop(context);
    CHECK(96, !end());
    CHECK(97, row_is(9, 0, 0) && row_is(10, 6, 14) && row_is(17, 6, 14) && row_is(18, 0, 0) &&
              near(pixels[12][8], 0x80800000));

    // The bounds clip. A layer can start with the content below it.
    d = plain;
    d.content[0] = d.content[1] = 8;
    d.content[2] = d.content[3] = 16;
    d.options = 1;
    begin(0, 1, 0, 1);
    push1(context, &d, 0);
    fill(0, 0, 12, 32, red);
    pop(context);
    d.options = 2;
    d.content[0] = 20;
    d.content[2] = 24;
    push1(context, &d, 0);
    pop(context);
    CHECK(98, !end());
    CHECK(99, pixels[10][10] == 0xffff0000 && pixels[10][14] == 0xff00ff00 && pixels[10][4] == 0xff00ff00 &&
              pixels[4][10] == 0xff00ff00 && pixels[10][22] == 0xff000000);

    // Unbalanced calls are errors, also for a clip inside of a layer.
    begin(0, 0, 0, 0);
    pop(context);
    CHECK(100, end() == 0x88990016);
    begin(0, 0, 0, 0);
    push(context, &plain, layer);
    push(context, &plain, layer);
    CHECK(101, end() == 0x88990013);
    begin(0, 0, 0, 0);
    push(context, &plain, layer);
    CHECK(102, FN(context, 42, unsigned, void *, void *)(context, 0, 0) == 0x88990016);
    CHECK(103, !end());
    begin(0, 0, 0, 0);
    push(context, &plain, layer);
    FN(context, 46, void)(context);
    CHECK(104, end() == 0x88990016);
    begin(0, 0, 0, 0);
    fill(0, 0, 32, 32, blue);
    CHECK(105, !end() && pixels[31][31] == 0xff0000ff && !DROP(layer));
    DROP(red);
    DROP(blue);
    return 0;
}

// An effect of the application with two inputs. Its graph is a blend transform,
// and after a change of its property the plain second input.
static struct { Object base; Object *graph; unsigned pass, prepared; } custom;
static unsigned custom_keep(Object *o) { (void)o; return 1; }
static unsigned custom_start(Object *o, Object *author, Object *graph) {
    // The second input, limited to the alpha of the first.
    static const unsigned desc[10] = {7, 1, 1, 7, 1, 1};
    Object *node;
    (void)o;
    unsigned hr = FN(author, 7, unsigned, unsigned, const void *, Object **)(author, 2, desc, &node);
    if (hr) return hr;
    hr = FN(graph, 4, unsigned, Object *)(graph, node);
    DROP(node);
    custom.graph = graph;
    return hr;
}
static unsigned custom_prepare(Object *o, unsigned change) {
    (void)o; (void)change;
    ++custom.prepared;
    return custom.pass ? FN(custom.graph, 11, unsigned, unsigned)(custom.graph, 1) : 0;
}
static unsigned custom_create(Object **out) {
    static void *methods[] = {0, custom_keep, custom_keep, custom_start, custom_prepare, 0};
    custom.base.v = methods;
    *out = &custom.base;
    return 0;
}
static unsigned custom_set(Object *o, const unsigned *value, unsigned size) {
    (void)o; (void)size;
    custom.pass = *value;
    return 0;
}
static int customs(void) {
    static const unsigned id[] = {0x5b0c71d2,0x4c1d7a35,0x9a3e4f8b,0x17c2d604};
    static const uint16_t schema[] = L"<?xml version='1.0'?><Effect>"
        L"<Property name='DisplayName' type='string' value='Inside'/><Property name='Author' type='string' value='Example'/>"
        L"<Property name='Category' type='string' value='Test'/><Property name='Description' type='string' value='Blend'/>"
        L"<Inputs><Input name='Below'/><Input name='Above'/></Inputs>"
        L"<Property name='Pass' type='uint32'><Property name='Default' type='uint32' value='0'/></Property></Effect>";
    static const unsigned props[8] = {87, 1, 0x42c00000, 0x42c00000, 0, 0, 0, 0};
    static unsigned below[64], above[64];
    for (unsigned i = 0; i < 64; ++i) {
        below[i] = i % 8 < 4 ? 0xffff0000 : 0x80800000;
        above[i] = i < 32 ? 0xff00ff00 : 0;
    }
    const void *binding[] = {L"Pass", (const void *)custom_set, 0};
    CHECK(110, !FN(factory, 23, unsigned, const void *, const void *, const void *, unsigned, void *)
                   (factory, id, schema, binding, 1, (void *)custom_create));
    union { unsigned v[2]; uint64_t bits; } size = {{8, 8}};
    unsigned (*bitmap)(Object *, uint64_t, const void *, unsigned, const void *, Object **) =
        FN(context, 57, unsigned, uint64_t, const void *, unsigned, const void *, Object **);
    Object *first, *second;
    CHECK(111, !bitmap(context, size.bits, below, 32, props, &first) && !bitmap(context, size.bits, above, 32, props, &second));
    Object *fx = effect(id, first);
    CHECK(112, fx != 0);
    FN(fx, 14, void, unsigned, Object *, int)(fx, 1, second, 1);
    Object *out = output(fx);
    float box[4];
    CHECK(113, !FN(context, 70, unsigned, Object *, float *)(context, out, box) &&
               !box[0] && !box[1] && box[2] == 8 && box[3] == 8);
    begin(0, 0, 0, 0);
    draw(out, 4, 4);
    CHECK(114, !end());
    CHECK(115, pixels[5][5] == 0xff00ff00 && near(pixels[5][9], 0x80008000) && !pixels[9][5] && !pixels[5][12]);
    CHECK(116, custom.prepared == 1);
    unsigned pass = 1;
    CHECK(117, set(fx, 0, &pass, 4));
    begin(0, 0, 1, 1);
    draw(out, 4, 4);
    CHECK(118, !end() && custom.prepared == 2);
    CHECK(119, pixels[5][9] == 0xff00ff00 && pixels[9][5] == 0xff0000ff);
    DROP(out);
    DROP(fx);
    DROP(first);
    DROP(second);
    return 0;
}

// An editor draws a line of text into a target of its own, flushes it, uses its
// bitmap, and goes on with the next line, all without EndDraw.
static int flushed(void) {
    static const float size[] = {8, 8};
    static const float red[] = {1, 0, 0, 1}, green[] = {0, 1, 0, 1}, all[] = {0, 0, 8, 8}, below[] = {0, 8, 8, 16};
    Object *line, *bitmap;
    CHECK(110, !FN(context, 12, unsigned, const float *, void *, void *, unsigned, Object **)(context, size, 0, 0, 0, &line));
    CHECK(111, !FN(line, 57, unsigned, Object **)(line, &bitmap));
    void (*show)(Object *, Object *, const float *, float, unsigned, const float *) =
        FN(context, 26, void, Object *, const float *, float, unsigned, const float *);
    void (*paint)(Object *, const float *) = FN(line, 47, void, const float *);
    unsigned (*flush)(Object *, void *, void *) = FN(line, 42, unsigned, void *, void *);
    begin(0, 0, 0, 1);
    FN(line, 48, void)(line);
    paint(line, red);
    CHECK(112, !flush(line, 0, 0));
    show(context, bitmap, all, 1, 0, 0);
    paint(line, green);
    CHECK(113, !flush(line, 0, 0));
    show(context, bitmap, below, 1, 0, 0);
    CHECK(114, !FN(line, 49, unsigned, void *, void *)(line, 0, 0));
    CHECK(115, !end());
    CHECK(116, near(pixels[4][4], 0xffff0000) && near(pixels[12][4], 0xff00ff00) && near(pixels[20][4], 0xff000000));
    DROP(bitmap);
    DROP(line);
    return 0;
}

void mainCRTStartup(void) {
    int code = setup();
    if (!code) code = blends();
    if (!code) code = strokes();
    if (!code) code = effects();
    if (!code) code = layers();
    if (!code) code = customs();
    if (!code) code = flushed();
    ExitProcess((unsigned)code);
}
