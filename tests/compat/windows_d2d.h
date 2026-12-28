// SPDX-License-Identifier: MIT
// Call the documented Win64 COM slots via the public DLL, including its
// ordinal import. Check the actual pixels in the independently acquired DC.
typedef struct { void **v; } D2Object;
typedef struct { unsigned type, format, alpha; float x, y; unsigned usage, level; } D2Props;
typedef struct { uintptr_t hwnd; unsigned width, height, flags, padding; } D2Window;
typedef struct { unsigned width, height; } D2Size;
#define D2_FN(o, slot, result, ...) ((result (*)(D2Object *, ##__VA_ARGS__))(o)->v[slot])
#define D2_DROP(o) D2_FN(o, 2, unsigned)(o)
#define D2_QUERY(o, id, result) D2_FN(o, 0, unsigned, const void *, D2Object **)(o, id, result)
#define D2_BEGIN(o) D2_FN(o, 48, void)(o)
#define D2_END(o, a, b) D2_FN(o, 49, unsigned, uint64_t *, uint64_t *)(o, a, b)

#include "windows_d2d_effects.h"
#include "windows_dwrite.h"
#include "windows_wic.h"
#include "windows_bitmap.h"
#include "windows_d3d11.h"
#include "windows_d3d10.h"
#include "windows_swap.h"
#include "windows_d2d_geometry.h"

// Paint the green background used by the 3 x 3 readback assertions below.
// The realization alone keeps the closed path alive after its caller lets go.
static __declspec(noinline) int test_realized_background(D2Object *ctx, D2Object *brush) {
    D2Object *factory, *path, *sink, *fill;
    D2_FN(ctx,3,void,D2Object **)(ctx,&factory);
    if (D2_FN(factory,10,unsigned,D2Object **)(factory,&path) ||
        D2_FN(path,17,unsigned,D2Object **)(path,&sink)) return 0;
    D2_DROP(factory);
    const float edges[] = {3,0,3,3,0,3};
    D2_FN(sink,5,void,uint64_t,unsigned)(sink,0,0);
    D2_FN(sink,6,void,const float *,unsigned)(sink,edges,3);
    D2_FN(sink,8,void,unsigned)(sink,1);
    if (D2_FN(sink,9,unsigned)(sink) || D2_DROP(sink) ||
        D2_FN(ctx,92,unsigned,D2Object *,float,D2Object **)(ctx,path,0.25f,&fill) ||
        D2_DROP(path) != 1) return 0;
    D2_FN(ctx,94,void,D2Object *,D2Object *)(ctx,fill,brush);
    return !D2_DROP(fill);
}

// The 4x2 bitmap covers 2x1 DIPs. Each 2x2 block has a single color so
// the result does not depend on tie breaking for nearest-neighbor sampling.
static int test_image_dpi(D2Object *ctx, D2Object *tex, D2Object *read, D2Object *immediate) {
    static const unsigned pixels[] = {
        0xffff0000,0xffff0000,0xff0000ff,0xff0000ff,
        0xffff0000,0xffff0000,0xff0000ff,0xff0000ff
    };
    static const struct {
        unsigned format, alpha;
        float xdpi, ydpi;
        unsigned options, padding;
        void *color_context;
    } props = {87,1,192,192,0,0,NULL};
    D2Object *image;
    D2Size size = {4,2};
    D2_FN(ctx,80,void,unsigned)(ctx,0);
    D2_FN(ctx,51,void,float,float)(ctx,96,96);
    if (D2_FN(ctx,57,unsigned,D2Size,const void *,unsigned,const void *,D2Object **)
            (ctx,size,pixels,16,&props,&image)) return 0;
    float x = 0, y = 0;
    D2_FN(image,7,void,float *,float *)(image,&x,&y);
    if (x != 192 || y != 192) return 0;
    void (*draw)(D2Object *,D2Object *,const float *,const float *,unsigned,unsigned) =
        D2_FN(ctx,83,void,D2Object *,const float *,const float *,unsigned,unsigned);
    D2_BEGIN(ctx);
    D2_FN(ctx,47,void,const float *)(ctx,(const float[]){0,1,0,1});
    draw(ctx,image,NULL,NULL,0,0);
    draw(ctx,image,(const float[]){1,2},(const float[]){1,0,2,1},0,0);
    D2_DROP(image);
    if (D2_END(ctx,NULL,NULL)) return 0;

    D2_FN(immediate,47,void,D2Object *,D2Object *)(immediate,read,tex);
    struct { unsigned *data; unsigned pitch, depth; } view;
    if (D2_FN(immediate,14,unsigned,D2Object *,unsigned,unsigned,unsigned,void *)(
            immediate,read,0,1,0,&view)) return 0;
    int ok = view.data && view.pitch >= 12 && !(view.pitch & 3);
    static const unsigned expected[] = {
        0xffff0000,0xff0000ff,0xff00ff00,
        0xff00ff00,0xff00ff00,0xff00ff00,
        0xff00ff00,0xff0000ff,0xff00ff00
    };
    for (unsigned row = 0; ok && row < 3; ++row)
        for (unsigned col = 0; col < 3; ++col)
            if (view.data[row * (view.pitch / 4) + col] != expected[row * 3 + col]) ok = 0;
    D2_FN(immediate,15,void,D2Object *,unsigned)(immediate,read,0);
    return ok;
}

static int test_context_target(D2Object *device, D2Object *d, D2Object *other) {
    static const unsigned surface_id[] = {0xcafcb56c,0x48896ac3,0x239e47bf,0xec60d2bb};
    static const unsigned context_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
    unsigned desc[11];
    for (unsigned i = 0; i < 11; ++i) desc[i] = 0;
    desc[0] = desc[1] = 3;
    desc[2] = desc[3] = desc[5] = 1;
    desc[4] = 87;
    desc[8] = 0x28;
    D2Object *ctx = NULL, *target = NULL, *surface = NULL, *copy = NULL;
    D2Object *tex = NULL, *read = NULL, *immediate = NULL;
    unsigned (*make)(D2Object *, const unsigned *, void *, D2Object **) =
        D2_FN(d, 5, unsigned, const unsigned *, void *, D2Object **);
    if (make(d, desc, NULL, &tex) || D2_QUERY(tex, surface_id, &surface) ||
        D2_FN(device,4,unsigned,unsigned,D2Object **)(device, 0, &ctx) ||
        D2_QUERY(ctx, context_id, &copy) || copy != ctx || D2_DROP(copy) != 1)
        return 0;
    D2_FN(ctx,73,void,D2Object **)(ctx, &copy);
    if (copy != device || !test_effects(ctx) || !test_custom_effect(ctx)) return 0;
    D2_DROP(copy);
    if (D2_FN(ctx,62,unsigned,D2Object *,void *,D2Object **)(ctx, surface, NULL, &target))
        return 0;
    D2_FN(ctx,74,void,D2Object *)(ctx, target);
    D2_DROP(target);
    D2_FN(ctx,75,void,D2Object **)(ctx, &copy);
    if (copy != target || D2_DROP(copy) != 1) return 0;
    // ID2D1DeviceContext has an additional run-description argument.
    // Validate its own method slot and delayed error reporting.
    D2_BEGIN(ctx);
    D2_FN(ctx,82,void,uint64_t,void *,void *,void *,unsigned)(ctx,0,NULL,NULL,NULL,0);
    if (D2_END(ctx, NULL, NULL) != 0x80070057) return 0;
    // Pixel drawing units must survive state restoration. Leave the DPI
    // doubled while drawing the 3x3 texture checked below.
    D2Object *factory, *state;
    D2_FN(ctx,3,void,D2Object **)(ctx,&factory);
    if (D2_FN(factory,20,unsigned,void *,void *,D2Object **)(factory,NULL,NULL,&state)) return 0;
    D2_DROP(factory);
    D2_FN(ctx,51,void,float,float)(ctx,192,192);
    D2_FN(ctx,80,void,unsigned)(ctx,1);
    D2_FN(ctx,43,void,D2Object *)(ctx,state);
    D2_FN(ctx,80,void,unsigned)(ctx,0);
    if (D2_FN(ctx,81,unsigned)(ctx)) return 0;
    D2_FN(ctx,44,void,D2Object *)(ctx,state);
    D2_DROP(state);
    float xdpi, ydpi;
    D2_FN(ctx,52,void,float *,float *)(ctx,&xdpi,&ydpi);
    if (D2_FN(ctx,81,unsigned)(ctx) != 1 || xdpi != 192 || ydpi != 192) return 0;
    const float color[] = {0, 1, 0, 1};
    D2_BEGIN(ctx);
    D2_FN(ctx,47,void,const float *)(ctx, (const float[]){1,0,0,1});
    // A solid brush from another context on the same D2D device remains
    // usable after its original context is released.
    D2Object *peer, *shared;
    static const float one[] = {0,0,1,1};
    if (D2_FN(device,4,unsigned,unsigned,D2Object **)(device,0,&peer) ||
        D2_FN(peer,8,unsigned,const float *,void *,D2Object **)(peer,color,NULL,&shared))
        return 0;
    D2_DROP(peer);
    if (!test_realized_background(ctx, shared)) return 0;
    D2_FN(ctx,17,void,const float *,D2Object *)(ctx,one,shared);
    D2_DROP(shared);
    // Source-only 2x1 atlas with a padded stride, sampled into a separate
    // target. The D2D bitmap must pin the source after the caller drops it.
    static const unsigned atlas_desc[11] = {2,1,1,1,87,1,0,0,8,0,0};
    static const unsigned data[3] = {0x80800000, 0xff0000ff, 0xdeadbeef};
    struct { const unsigned *data; unsigned pitch, depth; } initial = {data, 12, 0};
    static const unsigned props[8] = {0, 1, 0x42c00000, 0x42c00000, 0, 0, 0, 0};
    D2Object *atlas, *input, *image;
    if (make(d, atlas_desc, &initial, &atlas) || D2_QUERY(atlas, surface_id, &input) ||
        D2_FN(ctx,62,unsigned,D2Object *,const void *,D2Object **)(ctx, input, props, &image) ||
        D2_FN(image,12,unsigned)(image)) return 0;
    unsigned (*share)(D2Object *,const void *,D2Object *,const void *,D2Object **) =
        D2_FN(ctx,6,unsigned,const void *,D2Object *,const void *,D2Object **);
    D2Object *alias;
    if (share(ctx,surface_id,input,props,&alias) || D2_DROP(alias)) return 0;
    D2_DROP(input);
    D2_DROP(atlas);
    // Image bounds are independent of the clip or size of the bound target.
    // Rotating the image swaps the two extents and reverses the x axis.
    unsigned (*local_bounds)(D2Object *,D2Object *,float *) =
        D2_FN(ctx,70,unsigned,D2Object *,float *);
    unsigned (*world_bounds)(D2Object *,D2Object *,float *) =
        D2_FN(ctx,71,unsigned,D2Object *,float *);
    const float rotate[] = {0,1,-1,0,9,-2}, reset[] = {1,0,0,1,0,0};
    float box[4];
    D2_FN(ctx,30,void,const float *)(ctx,rotate);
    if (local_bounds(ctx,image,box) || box[0] || box[1] || box[2]!=2 || box[3]!=1 ||
        world_bounds(ctx,image,box) || box[0]!=8 || box[1]!=-2 || box[2]!=9 || box[3])
        return 0;
    D2_FN(ctx,30,void,const float *)(ctx,reset);
    const float dst[] = {1,1,3,2}, src[] = {0,0,2,1}, last[] = {0,2,1,3};
    D2_FN(ctx,85,void,D2Object *,const float *,float,unsigned,const float *,void *)
        (ctx, image, dst, 1, 0, src, NULL);
    D2_FN(ctx,26,void,D2Object *,const float *,float,unsigned,const float *)
        (ctx, image, last, 1, 1, src);
    // DrawImage maps the source rectangle's upper-left corner to the
    // requested target offset. Null offsets start at the target origin.
    const float offset[] = {1, 0}, blue_only[] = {1, 0, 2, 1};
    void (*draw_image)(D2Object *, D2Object *, const float *, const float *, unsigned, unsigned) =
        D2_FN(ctx, 83, void, D2Object *, const float *, const float *, unsigned, unsigned);
    draw_image(ctx, image, offset, NULL, 1, 0);
    draw_image(ctx, image, NULL, blue_only, 0, 0);
    D2_DROP(image);
    // CopyFromMemory must honor the source pitch and preserve pixels outside
    // a partial update. Read them back through the independent D3D texture.
    D2Size dimensions = {2,2};
    if (D2_FN(ctx,57,unsigned,D2Size,const void *,unsigned,const void *,D2Object **)
            (ctx, dimensions, NULL, 0, props, &image)) return 0;
    unsigned (*upload)(D2Object *,const unsigned *,const void *,unsigned) =
        D2_FN(image,10,unsigned,const unsigned *,const void *,unsigned);
    static const unsigned rows[] = {0,0,0xdeadbeef,0xff123456,0xff889900};
    static const unsigned sub[] = {1,1,2,2}, invalid[] = {1,0,3,1};
    static const unsigned replacement = 0xffabcdef;
    // A view created before upload must see later writes even after the
    // original bitmap has been released.
    static const unsigned bitmap_id[] = {0xa2296057,0x4099ea42,0x9f533b98,0x265450b6};
    if (share(ctx,bitmap_id,image,NULL,&alias) || alias == image) return 0;
    if (upload(image,NULL,rows,12) || !upload(image,invalid,rows,12) ||
        !upload(image,NULL,rows,4) || upload(image,sub,&replacement,4))
        return 0;
    D2_DROP(image);
    image = alias;
    const float lower[] = {0,1,2,2}, corner[] = {1,2};
    draw_image(ctx,image,corner,lower,0,0);
    // A matrix swaps R and B. Bounded source copy preserves unrelated pixels.
    static const unsigned matrix_id[] = {0x921f03d6,0x47df641c,0xbbb42d85,0x11ae5361};
    static const float swap_rb[20] = {0,0,1,0, 0,1,0,0, 1,0,0,0, 0,0,0,1, 0,0,0,0};
    D2Object *fx, *output;
    if (D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,matrix_id,&fx) ||
        D2_FN(fx,9,unsigned,unsigned,unsigned,const void *,unsigned)(fx,0,17,swap_rb,sizeof swap_rb))
        return 0;
    D2_FN(fx,14,void,unsigned,D2Object *,int)(fx,0,image,1);
    D2_FN(fx,18,void,D2Object **)(fx,&output);
    const float cell[] = {0,1,1,2}, origin[] = {0,1};
    draw_image(ctx,output,origin,cell,0,11);
    const float top_right[] = {2,0};
    draw_image(ctx,output,top_right,cell,0,5); // destination out
    draw_image(ctx,output,top_right,cell,0,6); // source atop transparent
    draw_image(ctx,output,NULL,cell,0,12); // mask invert over blue
    static const unsigned atlas_id[] = {0x913e2be4,0x4fe2fdcf,0x5424f0a5,0x08f44ff1};
    const float crop[] = {1,1,2,2}; // left, top, right, bottom
    D2Object *slice, *tile;
    if (D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,atlas_id,&slice) ||
        D2_FN(slice,9,unsigned,unsigned,unsigned,const void *,unsigned)(slice,0,8,crop,sizeof crop))
        return 0;
    D2_FN(slice,14,void,unsigned,D2Object *,int)(slice,0,image,1);
    D2_FN(slice,18,void,D2Object **)(slice,&tile);
    // Project the cropped texel with a translation and a nonconstant W.
    // The source rectangle is expressed in the output space of the effect.
    static const unsigned transform_id[] = {0xe8467b04,0x4b8aec61,0xd7d4deb5,0x5aeaeb3d};
    static const float projection[] = {2,0,0,.25f, 0,2,0,0, 0,0,1,0, 2,1,0,1};
    D2Object *transform, *projected;
    const unsigned hard = 1;
    if (D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,transform_id,&transform) ||
        D2_FN(transform,9,unsigned,unsigned,unsigned,const void *,unsigned)
            (transform,1,11,&hard,sizeof hard) ||
        D2_FN(transform,9,unsigned,unsigned,unsigned,const void *,unsigned)
            (transform,2,16,projection,sizeof projection)) return 0;
    D2_FN(transform,14,void,unsigned,D2Object *,int)(transform,0,tile,1);
    D2_FN(transform,18,void,D2Object **)(transform,&projected);
    D2_FN(fx,14,void,unsigned,D2Object *,int)(fx,0,projected,1);
    D2_DROP(projected);
    D2_DROP(transform);
    D2_DROP(tile);
    D2_DROP(fx);
    const float region[] = {2,1,3,2};
    draw_image(ctx,output,top_right,region,0,9); // add over the cleared pixel
    // Flood has no bitmap input. The color matrix swaps red to blue,
    // so the premultiplied intensity added to the previous texel is 26.
    static const unsigned flood_id[] = {0x61c23c20,0x4d8eae69,0x0750cf94,0xf238f68d};
    static const float tint[] = {1,0,0,.1f};
    D2Object *flood, *solid;
    if (D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,flood_id,&flood) ||
        D2_FN(flood,9,unsigned,unsigned,unsigned,const void *,unsigned)(flood,0,8,tint,sizeof tint))
        return 0;
    D2_FN(flood,18,void,D2Object **)(flood,&solid);
    D2_FN(slice,14,void,unsigned,D2Object *,int)(slice,0,solid,1);
    D2_DROP(solid);
    D2_DROP(flood);
    D2_DROP(slice);
    if (local_bounds(ctx,output,box) || box[0]!=2 || box[1]!=.8f ||
        box[2]!=3.2f || box[3]!=3) return 0;
    draw_image(ctx,output,top_right,region,0,9);
    D2_DROP(output);
    D2_DROP(image);
    if (D2_END(ctx, NULL, NULL)) return 0;
    // An explicitly separate ID2D1Device remains a distinct resource domain
    // even when both were created with the same IDXGIDevice.
    if (D2_FN(other,4,unsigned,unsigned,D2Object **)(other,0,&peer) ||
        D2_FN(peer,8,unsigned,const float *,void *,D2Object **)(peer,color,NULL,&shared))
        return 0;
    D2_BEGIN(ctx);
    D2_FN(ctx,17,void,const float *,D2Object *)(ctx,one,shared);
    D2_DROP(peer);
    D2_DROP(shared);
    if (D2_END(ctx,NULL,NULL) != 0x88990015) return 0;
    desc[7] = 3;
    desc[8] = 0;
    desc[9] = 0x20000;
    if (make(d, desc, NULL, &read)) return 0;
    D2_FN(d,40,void,D2Object **)(d, &immediate);
    D2_FN(immediate,47,void,D2Object *,D2Object *)(immediate, read, tex);
    struct { unsigned *data; unsigned pitch, depth; } view;
    if (D2_FN(immediate,14,unsigned,D2Object *,unsigned,unsigned,unsigned,void *)(
            immediate, read, 0, 1, 0, &view) || !view.data || view.pitch < 12 ||
        view.data[0] != 0xff563400 || view.data[1] != 0xff807f00 || view.data[2] != 0xffefcdc5 ||
        view.data[view.pitch / 4] != 0xff563412 || view.data[2 * (view.pitch / 4) + 2] != 0xffabcdef ||
        view.data[2 * (view.pitch / 4) + 1] != 0xff123456 ||
        view.data[view.pitch / 4 + 1] != 0xff807f00 || view.data[view.pitch / 4 + 2] != 0xff0000ff ||
        view.data[2 * (view.pitch / 4)] != 0xff403f80)
        return 0;
    D2_FN(immediate,15,void,D2Object *,unsigned)(immediate, read, 0);
    if (!test_image_dpi(ctx,tex,read,immediate)) return 0;
    D2_FN(ctx,74,void,D2Object *)(ctx, NULL);
    D2_DROP(surface);
    if (D2_DROP(ctx)) return 0;
    D2_DROP(immediate);
    D2_DROP(read);
    D2_DROP(tex);
    return 1;
}

typedef struct {
    void **v;
    unsigned refs, calls;
    D2Object *sender, *access, *expected;
    int64_t token;
} D2Listener;
static unsigned d2_listener_ref(D2Listener *o) { return ++o->refs; }
static unsigned d2_listener_drop(D2Listener *o) { return --o->refs; }
static unsigned d2_listener_event(D2Listener *o, D2Object *sender, D2Object *args) {
    static const unsigned changed[] = {0x3a31ac7d,0x4e7a28bf,0x67712485,0x380f489d};
    D2Object *copy;
    if (sender != o->sender || !args || D2_QUERY(args,changed,&copy)) return 1;
    D2_DROP(copy);
    if (D2_FN(o->access,3,unsigned,D2Object **)(o->access,&copy) || copy != o->expected) return 1;
    D2_DROP(copy);
    if (D2_FN(sender,8,unsigned,int64_t)(sender,o->token)) return 1;
    ++o->calls;
    return 0;
}

static __declspec(noinline) int test_composition_svg(D2Object *ctx) {
    typedef struct { float w,h; } Viewport;
    static const unsigned context5[] = {0x7836d248,0x4df668cc,0x99dee8b9,0xb72ef61b};
    static const unsigned document[] = {0x86b88e4d,0x4d7bafa4,0xa568e488,0xec0a4a1c};
    static const char xml[] = "<svg width='3' height='2' xmlns='http://www.w3.org/2000/svg'>"
                              "<rect width='1' height='2' fill='#ff0000'/></svg>";
    static const uintptr_t wc[10] = {80,(uintptr_t)window_proc,0,0,0,0,0,0,(uintptr_t)L"WXE64Svg",0};
    D2Object *context, *svg, *copy;
    if (D2_QUERY(ctx,context5,&context)) return 0;
    uint16_t atom = RegisterClassExW(wc);
    uintptr_t hwnd = CreateWindowExW(0,atom,L"SVG",0x80000000,0,0,40,40,0,0,0,NULL);
    if (!atom || !hwnd) return 0;
    MemoryStream *stream;
    unsigned (*load)(D2Object *,MemoryStream *,Viewport,D2Object **) =
        D2_FN(context,115,unsigned,MemoryStream *,Viewport,D2Object **);
    if (CreateStreamOnHGlobal(NULL,1,&stream) || stream->v->write(stream,"invalid",7,NULL) ||
        stream->v->seek(stream,0,0,NULL) || !load(context,stream,(Viewport){3,2},&svg) || svg ||
        stream->v->release(stream)) return 0;
    static const uint16_t wide[] = L"\ufeff<svg width='3' height='2'><rect width='1' height='1'/></svg>";
    if (CreateStreamOnHGlobal(NULL,1,&stream) || stream->v->write(stream,wide,sizeof wide-2,NULL) ||
        stream->v->seek(stream,0,0,NULL) || load(context,stream,(Viewport){1,1},&svg) ||
        stream->v->release(stream) || D2_DROP(svg)) return 0;
    if (CreateStreamOnHGlobal(NULL,1,&stream) || stream->v->write(stream,xml,sizeof xml-1,NULL) ||
        stream->v->seek(stream,0,0,NULL) || load(context,stream,(Viewport){3,2},&svg) ||
        stream->v->release(stream) || D2_QUERY(svg,document,&copy) || copy != svg) return 0;
    D2_DROP(copy);
    Viewport saved;
    if (D2_FN(svg,5,Viewport *,Viewport *)(svg,&saved) != &saved || saved.w != 3 || saved.h != 2 ||
        D2_FN(svg,4,unsigned,Viewport)(svg,(Viewport){1,1}) ||
        D2_FN(svg,4,unsigned,Viewport)(svg,saved)) return 0;
    D2_FN(context,116,void,D2Object *)(context,svg);
    D2_DROP(svg);
    D2_DROP(context);
    return DestroyWindow(hwnd) != 0;
}

static __declspec(noinline) int test_drawing_surface(D2Object *device) {
    typedef struct { float w, h; } Dimensions;
    static const unsigned surface_id[] = {0x1527540d,0x47a642c7,0x8f6608a4,0xfb0da979};
    static const unsigned interop_id[] = {0xfd04e6e3,0x4c3cfe0c,0x76a019ab,0xee76a501};
    static const unsigned context_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
    D2Object *drawing, *surface, *link, *ctx, *target, *pixels;
    Dimensions size = {3,2};
    D2Size offset;
    unsigned value;
    if (D2_FN(device,6,unsigned,Dimensions,unsigned,unsigned,D2Object **)(device,size,87,1,&drawing) ||
        D2_QUERY(drawing,surface_id,&surface) || D2_QUERY(surface,interop_id,&link) ||
        D2_FN(drawing,6,unsigned,unsigned *)(drawing,&value) || value != 1 ||
        D2_FN(drawing,7,unsigned,unsigned *)(drawing,&value) || value != 87 ||
        !D2_FN(link,4,unsigned)(link)) return 0;
    unsigned (*begin)(D2Object *,int *,const unsigned *,D2Object **,D2Size *) =
        D2_FN(link,3,unsigned,int *,const unsigned *,D2Object **,D2Size *);
    int outside[] = {0,0,4,2};
    if (!begin(link,outside,context_id,&ctx,&offset) || ctx ||
        begin(link,NULL,context_id,&ctx,&offset) || offset.width || offset.height ||
        !begin(link,NULL,context_id,&target,&offset) || target) return 0;
    D2_FN(ctx,47,void,const float *)(ctx,(const float[]){0,1,0,1});
    if (!test_composition_svg(ctx)) return 0;
    D2_FN(ctx,75,void,D2Object **)(ctx,&target);
    if (!target || D2_FN(link,4,unsigned)(link) ||
        D2_FN(target,13,unsigned,D2Object **)(target,&pixels)) return 0;
    struct { int pitch; unsigned char *data; } map;
    if (D2_FN(pixels,9,unsigned,void *,unsigned)(pixels,&map,1) || map.pitch < 12 ||
        *(unsigned *)map.data != 0xffff0000 || *(unsigned *)(map.data + map.pitch + 8) != 0xff00ff00 ||
        D2_FN(pixels,10,unsigned)(pixels)) return 0;
    D2_DROP(pixels);
    D2_DROP(target);
    D2_DROP(ctx);
    if (D2_FN(link,5,unsigned,D2Size)(link,(D2Size){5,4}) ||
        D2_FN(drawing,8,unsigned,Dimensions *)(drawing,&size) || size.w != 5 || size.h != 4) return 0;
    return !D2_DROP(link) && !D2_DROP(surface) && !D2_DROP(drawing);
}

static __declspec(noinline) int test_composition_device(D2Object *first, D2Object *second) {
    static const unsigned bridge[] = {0x25297d5c,0x4c9c3ad4,0x6ae3cfb5,0x30235138};
    static const unsigned interop[] = {0xa116ff71,0x4c8af8bf,0x7770989c,0xc8a9329a};
    static const unsigned graphics[] = {0xfb22c6e1,0x466780a2,0xeadb3699,0x95feeef6};
    struct { unsigned fields[4]; const Unit *value; } name =
        {{1,33,0,0},L"Windows.UI.Composition.Compositor"};
    uintptr_t base = LoadLibraryA("combase.dll");
    unsigned (*init)(unsigned) = GetProcAddress(base,"RoInitialize");
    void (*leave)(void) = GetProcAddress(base,"RoUninitialize");
    unsigned (*activate)(void *,D2Object **) = GetProcAddress(base,"RoActivateInstance");
    D2Object *owner, *link, *device, *access, *copy;
    if (!init || !leave || !activate || init(1) > 1 || activate(&name,&owner) ||
        D2_QUERY(owner,bridge,&link) ||
        D2_FN(link,5,unsigned,D2Object *,D2Object **)(link,owner,&device) != 0x80004002 || device ||
        D2_FN(link,5,unsigned,D2Object *,D2Object **)(link,first,&device) ||
        D2_QUERY(device,interop,&access) || D2_QUERY(access,graphics,&copy) || copy != device)
        return 0;
    D2_DROP(copy);
    if (D2_FN(access,3,unsigned,D2Object **)(access,&copy) || copy != first) return 0;
    D2_DROP(copy);
    if (!test_drawing_surface(device)) return 0;
    void *handler[] = {0,d2_listener_ref,d2_listener_drop,d2_listener_event};
    D2Listener observer = {handler,1,0,device,access,second,0};
    if (D2_FN(device,7,unsigned,void *,int64_t *)(device,&observer,&observer.token) ||
        !observer.token || observer.refs != 2 ||
        D2_FN(access,4,unsigned,D2Object *)(access,second) ||
        observer.calls != 1 || observer.refs != 1 ||
        D2_FN(access,3,unsigned,D2Object **)(access,&copy) || copy != second) return 0;
    D2_DROP(copy);
    if (D2_FN(access,4,unsigned,D2Object *)(access,first) || observer.calls != 1) return 0;
    if (D2_DROP(access) || D2_DROP(device) || D2_DROP(link) || D2_DROP(owner)) return 0;
    leave();
    return 1;
}

static __declspec(noinline) int test_factory2(D2Object *f, D2Object *dx) {
    static const unsigned factory2[] = {0x94f81a73,0x43769212,0x6ab1589c,0x92390d3a};
    static const unsigned device1[] = {0xd21768e1,0x482323a4,0x3e7c4ba1,0x58d685ba};
    static const unsigned context1[] = {0xd37f57e4,0x459f6908,0x2fe799a1,0x8799f724};
    static const unsigned realization[] = {0xa16907d7,0x4801bc02,0xf78ce899,0x74f785f4};
    D2Object *copy, *device, *context, *path, *sink, *fill, *stroke;
    if (D2_QUERY(f, factory2, &copy) || copy != f) return 0;
    D2_DROP(copy);
    if (D2_FN(f,27,unsigned,D2Object *,D2Object **)(f,dx,&device) ||
        D2_QUERY(device, device1, &copy) || copy != device || D2_DROP(copy) != 1 ||
        D2_FN(device,9,unsigned)(device)) return 0;
    D2_FN(device,10,void,unsigned)(device,1);
    if (D2_FN(device,9,unsigned)(device) != 1 ||
        D2_FN(device,11,unsigned,unsigned,D2Object **)(device,0,&context) ||
        D2_QUERY(context,context1,&copy) || copy != context || D2_DROP(copy) != 1 ||
        D2_FN(f,10,unsigned,D2Object **)(f,&path) ||
        D2_FN(path,17,unsigned,D2Object **)(path,&sink) || D2_FN(sink,9,unsigned)(sink) ||
        D2_DROP(sink)) return 0;
    if (D2_FN(context,92,unsigned,D2Object *,float,D2Object **)(context,path,0,&fill) != 0x80070057 ||
        fill || D2_FN(context,92,unsigned,D2Object *,float,D2Object **)(context,path,0.25f,&fill) ||
        D2_QUERY(fill,realization,&copy) || copy != fill || D2_DROP(copy) != 1 ||
        D2_FN(context,93,unsigned,D2Object *,float,float,void *,D2Object **)(
            context,path,0.25f,1,NULL,&stroke)) return 0;
    return D2_DROP(path) == 2 && !D2_DROP(context) && !D2_DROP(fill) &&
           !D2_DROP(stroke) && !D2_DROP(device);
}

static int test_factory_device(D2Object *f) {
    static const unsigned dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    static const unsigned device[] = {0x47dd575d,0x4cddac05,0x029b4980,0x4cf416cd};
    D3Create make = GetProcAddress(LoadLibraryA("d3d11.dll"), "D3D11CreateDevice");
    D2Object *d = NULL, *dx = NULL, *a = (void *)1, *b = NULL, *copy = NULL;
    unsigned (*create)(D2Object *, D2Object *, D2Object **) =
        D2_FN(f, 17, unsigned, D2Object *, D2Object **);
    if (!make || make(NULL, 5, 0, 0x20, NULL, 0, 7, (void **)&d, NULL, NULL) ||
        D2_QUERY(d, dxgi, &dx) || create(f, NULL, &a) != 0x80070057 || a ||
        create(f, f, &a) != 0x80004002 || a || create(f, dx, &a) || !a ||
        create(f, dx, &b) || !b || a == b || D2_QUERY(a, device, &copy) || copy != a)
        return 0;
    D2_DROP(copy);
    author_level = D2_FN(d, 37, unsigned)(d);
    if (!test_factory2(f, dx) || !test_composition_device(a,b) || !test_context_target(a, d, b)) return 0;
    D2_DROP(dx);
    D2_DROP(d);
    D2_FN(a, 3, void, D2Object **)(a, &copy);
    if (copy != f) return 0;
    D2_DROP(copy);
    D2_FN(a, 6, void, uint64_t)(a, 0x102030405ull);
    D2_FN(a, 8, void, unsigned)(a, 0);
    return D2_FN(a, 7, uint64_t)(a) == 0x102030405ull &&
           D2_FN(b, 7, uint64_t)(b) != 0x102030405ull && !D2_DROP(b) && !D2_DROP(a);
}

static int test_dxgi(void) {
    static const unsigned factory[] = {0x7b7166ec,0x44ae21c7,0xaec91ab2,0x69e31a32};
    static const unsigned factory1[] = {0x770aae78,0x4dbaf26f,0x3c2529a8,0x87b3d183};
    static const unsigned unknown[] = {0,0,0xc0,0x46000000};
    static const unsigned invalid[] = {0x770aae78,0x4dbaf26f,0x3c2529a8,0};
    uintptr_t d3d = LoadLibraryA("d3d11.dll");
    unsigned (*create)(void *, unsigned, uintptr_t, unsigned, const unsigned *, unsigned,
                       unsigned, void **, unsigned *, void **) = GetProcAddress(d3d, "D3D11CreateDevice");
    void *device;
    unsigned level = 1;
    if (!d3d || !create || create(NULL, 1, 0, 0, NULL, 0, 7, NULL, NULL, NULL) != 0x80070057 ||
        !test_d3d_level(create, 0xb000) || !test_d3d_level(create, 0xa000) ||
        !test_d3d_device(create, 5) || !test_d3d_device(create, 1) ||
        create(NULL, 1, 0, 0, NULL, 0, 0, NULL, &level, NULL) != 0x80070057)
        return 0;
    uintptr_t d3d10 = LoadLibraryA("d3d10_1.dll");
    unsigned (*create10)(void *, unsigned, uintptr_t, unsigned, unsigned, unsigned, void **) =
        GetProcAddress(d3d10, "D3D10CreateDevice1");
    device = (void *)1;
    if (!d3d10 || !create10 ||
        create10(NULL, 0, 0, 0x20, 0xa100, 32, &device) != 0x887a0004 || device ||
        !test_d3d10(create10) ||
        create10(NULL, 3, d3d10, 0, 0xa000, 32, &device) != 0x887a0004 || device ||
        create10(NULL, 0, 0, 0, 0xa000, 32, NULL) != 0x80070057 ||
        create10(NULL, 4, 0, 0, 0xa000, 32, &device) != 0x80070057 ||
        create10(NULL, 3, 0, 0, 0xa000, 32, &device) != 0x80070057 ||
        create10(NULL, 0, d3d10, 0, 0xa000, 32, &device) != 0x80070057 ||
        create10((void *)1, 5, 0, 0, 0xa000, 32, &device) != 0x80070057 ||
        create10(NULL, 0, 0, 0, 0xb000, 32, &device) != 0x80070057 ||
        create10(NULL, 0, 0, ~0u, 0xa000, 32, &device) != 0x80070057)
        return 0;
    device = (void *)1;
    if (create10(NULL, 0, 0, 0, 0xa000, 7, &device) != 0x80070057 || device)
        return 0;
    uintptr_t dll = LoadLibraryA("dxgi.dll");
    unsigned (*make)(const void *, D2Object **) = GetProcAddress(dll, "CreateDXGIFactory1");
    D2Object *f = (void *)1, *copy;
    unsigned (*legacy)(const void *, D2Object **) = GetProcAddress(dll, "CreateDXGIFactory");
    D2Object *first = NULL;
    if (!dll || !legacy || legacy(invalid, &f) != 0x80004002 || f ||
        legacy(factory, &f) || !f || D2_QUERY(f, unknown, &copy) || copy != f ||
        D2_DROP(copy) != 1 || D2_FN(f,7,unsigned,unsigned,D2Object **)(f,0,&first) || !first ||
        D2_DROP(f) != 1 || D2_FN(first,6,unsigned,const void *,D2Object **)(first,factory,&copy) ||
        copy != f || D2_DROP(first) || D2_DROP(copy))
        return 0;
    if (!make || make(invalid, &f) != 0x80004002 || f ||
        make(factory1, &f) || !f || D2_QUERY(f, factory, &copy) || copy != f ||
        D2_DROP(copy) != 1 || D2_QUERY(f, unknown, &copy) || copy != f || D2_DROP(copy) != 1)
        return 0;
    static const unsigned dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    unsigned count = 0;
    for (; count <= 2; ++count) {
        D2Object *adapter = NULL, *dx, *device = NULL;
        unsigned hr = D2_FN(f,12,unsigned,unsigned,D2Object **)(f,count,&adapter);
        if (hr == 0x887a0002 && !adapter) break;
        if (hr || !adapter || D2_FN(f,7,unsigned,unsigned,D2Object **)(f,count,&copy) ||
            copy != adapter) return 0;
        D2_DROP(copy);
        if (create(adapter,0,0,0,NULL,0,7,(void **)&device,NULL,NULL) ||
            D2_QUERY(device,dxgi,&dx)) return 0;
        D2_DROP(device);
        D2_DROP(adapter);
        if (D2_FN(dx,7,unsigned,D2Object **)(dx,&copy) || copy != adapter ||
            D2_DROP(dx) || D2_FN(copy,6,unsigned,const void *,D2Object **)(copy,factory1,&device) ||
            device != f || D2_DROP(copy) || D2_DROP(device) != 1) return 0;
    }
    if (!count || count > 2 || D2_FN(f,7,unsigned,unsigned,D2Object **)(f,count,&copy) != 0x887a0002 ||
        copy) return 0;
    copy = (void *)1;
    return D2_FN(f, 13, int)(f) &&
           D2_FN(f, 11, unsigned, uintptr_t, D2Object **)(f, 0, &copy) == 0x887a0004 && !copy &&
           !D2_DROP(f);
}

#include "windows_dxgi_surface.h"

static int test_dwm(uintptr_t hwnd) {
    uintptr_t dll = LoadLibraryA("dwmapi.dll");
    unsigned (*composition)(int *) = GetProcAddress(dll, "DwmIsCompositionEnabled");
    unsigned (*flush)(void) = GetProcAddress(dll, "DwmFlush");
    unsigned (*attribute)(uintptr_t,unsigned,void *,unsigned) =
        GetProcAddress(dll, "DwmGetWindowAttribute");
    int (*window_rect)(uintptr_t,int *) =
        GetProcAddress(LoadLibraryA("user32.dll"), "GetWindowRect");
    int enabled = 1, hidden = 1, rect[4], frame[4];
    if (!dll || !composition || !flush || !attribute || !window_rect ||
        composition(NULL) != 0x80070057 || composition(&enabled) || enabled ||
        flush() != 0x80263001 || !window_rect(hwnd,rect) ||
        attribute(hwnd,9,frame,4) != 0x80070057 || attribute(hwnd,9,frame,16) ||
        attribute(hwnd,14,&hidden,4) || hidden)
        return 0;
    for (unsigned i = 0; i < 4; ++i)
        if (rect[i] != frame[i]) return 0;
    return 1;
}

// A compatible target must accept brushes from its parent. The bitmap is
// live before drawing starts and still usable after the target is released.
static int test_compatible_target(D2Object *t, D2Object *brush) {
    static const unsigned bitmap_rt[] = {0x2cd90695,0x11dc12e2,0x1100ed9f,0xf955a043};
    unsigned (*make)(D2Object *, float *, D2Size *, unsigned *, unsigned, D2Object **) =
        D2_FN(t,12,unsigned,float *,D2Size *,unsigned *,unsigned,D2Object **);
    D2Object *child = (D2Object *)1, *bitmap = NULL, *copy = NULL;
    D2Size zero = {0, 3}, size;
    float logical[] = {7.5f, 4};
    if (!make(t,NULL,&zero,NULL,0,&child) || child ||
        make(t,logical,NULL,NULL,0,&child) || !child ||
        D2_QUERY(child,bitmap_rt,&copy) || copy != child || D2_DROP(copy) != 1) return 0;
    float dpi[2];
    D2_FN(child,52,void,float *,float *)(child,dpi,dpi+1);
    D2_FN(child,54,D2Size *,D2Size *)(child,&size);
    if (size.width != 8 || size.height != 4 || dpi[0] < 102.39f || dpi[0] > 102.41f || dpi[1] != 96 ||
        D2_FN(child,57,unsigned,D2Object **)(child,&bitmap) || !bitmap) return 0;
    float box[] = {0,0,7.5f,4}, dest[] = {0,0,8,4};
    D2_BEGIN(child);
    D2_FN(child,17,void,float *,D2Object *)(child,box,brush);
    if (D2_END(child,NULL,NULL) || D2_DROP(child)) return 0;
    D2_BEGIN(t);
    D2_FN(t,26,void,D2Object *,float *,float,unsigned,float *)(t,bitmap,dest,1.f,0,NULL);
    return !D2_END(t,NULL,NULL) && !D2_DROP(bitmap);
}

// Tile a 2 x 2 bitmap: both extend modes, the brush transform, filtering,
// opacity and a brush whose bitmap is taken away again.
static int test_bitmap_brush(D2Object *t, uintptr_t dc, unsigned (*pixel)(uintptr_t,int,int), int o) {
    static const unsigned brush1[] = {0x41343a53,0x49a2e41a,0x7921cd91,0xe562bb3b};
    static const unsigned texels[] = {0xffff0000,0xff00ff00,0xff0000ff,0xffffffff};
    struct { unsigned format, alpha; float x, y; } desc = {87,1,96,96};
    unsigned sampling[] = {1,2,0}, wrong[] = {3,0,0};
    float box[] = {0,0,8,8}, black[] = {0,0,0,1}, move[] = {1,0,0,1,1,0}, half[] = {1,0,0,1,.5f,0};
    D2Object *image = NULL, *b = NULL, *copy = NULL;
    unsigned (*make)(D2Object *,D2Object *,unsigned *,void *,D2Object **) =
        D2_FN(t,7,unsigned,D2Object *,unsigned *,void *,D2Object **);
    if (D2_FN(t,4,unsigned,D2Size,const void *,unsigned,void *,D2Object **)(t,(D2Size){2,2},texels,8,&desc,&image) ||
        make(t,image,wrong,NULL,&copy) != 0x80070057 || copy || make(t,image,sampling,NULL,&b) || !b) return 1;
    if (D2_QUERY(b,brush1,&copy) || copy != b || D2_DROP(copy) != 1 || D2_FN(b,12,unsigned)(b) != 1 ||
        D2_FN(b,13,unsigned)(b) != 2 || D2_FN(b,14,unsigned)(b)) return 2;
    D2_FN(b,15,void,D2Object **)(b,&copy);
    if (copy != image || D2_DROP(copy) != 2) return 3;
#define FILL() (D2_BEGIN(t), D2_FN(t,47,void,float *)(t,black), \
                D2_FN(t,17,void,float *,D2Object *)(t,box,b), D2_END(t,NULL,NULL))
    if (FILL() || pixel(dc,o+5,o+1) != 0xffffff || pixel(dc,o+4,o+2) != 0xff0000 ||
        pixel(dc,o,o+4) != 0xff || pixel(dc,o+3,o+3) != 0xff00 || pixel(dc,o+8,o+1)) return 4;
    D2_FN(b,5,void,float *)(b,move);
    if (FILL() || pixel(dc,o+1,o) != 0xff || pixel(dc,o,o) != 0xff00) return 5;
    D2_FN(b,5,void,float *)(b,half);
    D2_FN(b,10,void,unsigned)(b,1);
    if (FILL() || pixel(dc,o+1,o) != 0x8080) return 6;
    D2_FN(b,5,void,float *)(b,move);
    D2_FN(b,8,void,unsigned)(b,0);
    D2_FN(b,9,void,unsigned)(b,0);
    D2_FN(b,10,void,unsigned)(b,0);
    if (FILL() || pixel(dc,o+7,o+7) != 0xffffff || pixel(dc,o,o) != 0xff) return 7;
    D2_FN(b,4,void,float)(b,.5f);
    if (FILL() || pixel(dc,o,o) != 0x80) return 8;
    D2_FN(b,11,void,D2Object *)(b,NULL);
    if (FILL() || pixel(dc,o,o) || D2_DROP(image) || D2_DROP(b)) return 9;
#undef FILL
    return 0;
}

int test_d2d(int visible) {
    int icons = test_icon_pixels();
    if (icons) return 2400 + icons;
    if (!test_dwrite()) return 232;
    if (!test_wic()) return 2350;
    if (!test_dxgi())
        return 100;
    static const unsigned factory[] = {0x06152247,0x465a6f50,0x8b114592,0x07603bfd};
    static const unsigned factory1[] = {0xbb12d362,0x4b9adaee,0xba141daa,0x1ffa1c40};
    static const unsigned multi[] = {0x31e6e7bc,0x4d46e0ff,0xa8a0648c,0xd3151cc4};
    static const unsigned invalid[] = {0x06152247,0x465a6f50,0x8b114592,0};
    uintptr_t dll = LoadLibraryA("d2d1.dll"), gdi = LoadLibraryA("gdi32.dll");
    unsigned (*make)(unsigned, const void *, const unsigned *, D2Object **) =
        GetProcAddress(dll, (const char *)(uintptr_t)1);
    if (!make || (void *)make != GetProcAddress(dll, "D2D1CreateFactory"))
        return 101;
    D2Object *f = (void *)1, *m, *copy, *t = (void *)1, *b;
    if (make(0, NULL, NULL, &f) != 0x80070057 || f ||
        make(0, invalid, NULL, &f) != 0x80004002 || f ||
        make(2, factory, NULL, &f) != 0x80070057 || f ||
        make(0, factory, NULL, &f) || !f || D2_DROP(f) ||
        make(1, factory1, NULL, &f) || !f)
        return 102;
    if (!test_wic_target(f)) return 2351;
    if (D2_QUERY(f, factory, &copy) || copy != f || D2_DROP(copy) != 1 ||
        D2_QUERY(f, multi, &m) || !m || !D2_FN(m, 3, int)(m))
        return 103;
    D2_FN(m, 4, void)(m);
    float x = 0, y = 0;
    D2_FN(f, 4, void, float *, float *)(f, &x, &y);
    D2_FN(m, 5, void)(m);
    if (x <= 0 || y <= 0 || D2_DROP(m) != 1)
        return 104;
    D2Object *other_factory = NULL;
    if (make(1, factory1, NULL, &other_factory) ||
        !test_factory_registration(f, other_factory) || D2_DROP(other_factory)) return 192;
    if (!test_factory_device(f)) return 191;
    int geometry = test_geometries(f);
    if (geometry) return 2500 + geometry;
    int surface_status = test_dxgi_surface(f);
    if (surface_status) return surface_status;

    uintptr_t (*new_dc)(uintptr_t) = GetProcAddress(gdi, "CreateCompatibleDC");
    uintptr_t (*bitmap)(uintptr_t, int, int) = GetProcAddress(gdi, "CreateCompatibleBitmap");
    uintptr_t (*select)(uintptr_t, uintptr_t) = GetProcAddress(gdi, "SelectObject");
    int (*del)(uintptr_t) = GetProcAddress(gdi, "DeleteObject");
    int (*del_dc)(uintptr_t) = GetProcAddress(gdi, "DeleteDC");
    unsigned (*pixel)(uintptr_t, int, int) = GetProcAddress(gdi, "GetPixel");
    uintptr_t (*get_dc)(uintptr_t) = GetProcAddress(LoadLibraryA("user32.dll"), "GetDC");
    if (!new_dc || !bitmap || !select || !del || !del_dc || !pixel || !get_dc) return 105;
    uintptr_t dc, image = 0, old = 0, hwnd = 0;
    D2Props props = {1,87,3,96,96,0,0};
    {
        uintptr_t dc = new_dc(0), image = bitmap(dc, 4, 4), old = select(dc, image);
        if (!dc || !image || !old) return 2450;
        int bitmap_status = test_bitmap_bits(gdi, dc);
        if (bitmap_status) return bitmap_status;
        uintptr_t (*dib)(uintptr_t, const void *, unsigned, const void *, const void *, unsigned) =
            GetProcAddress(gdi, "CreateDIBitmap");
        int (*stretch)(uintptr_t,int,int,int,int,int,int,int,int,const void *,const void *,unsigned,unsigned) =
            GetProcAddress(gdi, "StretchDIBits");
        if (!dib || !stretch) return 2451;
        // Two bottom-up rows of BGR with two padding bytes per row.
        static unsigned info[] = {40,2,2,0x180001,0,16,0,0,0,0};
        unsigned char rgb[] = {255,0,0, 255,255,255, 7,7, 0,0,255, 0,255,0, 7,7};
        uintptr_t sample = dib(dc, info, 4, rgb, info, 0);
        if (!sample || select(dc, sample) != image || pixel(dc,0,0) != 0xff ||
            pixel(dc,1,0) != 0xff00 || pixel(dc,0,1) != 0xff0000 ||
            select(dc, image) != sample || !del(sample)) return 2452;
        if (stretch(dc,-1,0,4,4,0,0,2,2,rgb,info,0,0xcc0020) != 2 ||
            pixel(dc,0,0) != 0xff || pixel(dc,1,0) != 0xff00 ||
            pixel(dc,0,3) != 0xff0000 || pixel(dc,2,3) != 0xffffff) return 2453;
        info[2] = -2;
        info[3] = 0x200001;
        unsigned bgra[] = {0x112233,0x445566,0x778899,0xaabbcc};
        if (stretch(dc,0,0,4,4,1,0,1,2,bgra,info,0,0xcc0020) != 2 ||
            pixel(dc,1,1) != 0x665544 || pixel(dc,3,3) != 0xccbbaa) return 2454;
        info[4] = 5;
        if (dib(dc, info, 4, bgra, info, 0) ||
            stretch(dc,0,0,4,4,0,0,2,2,bgra,info,0,0xcc0020)) return 2455;
        if (select(dc, old) != image || !del(image) || !del_dc(dc)) return 2456;
    }
    if (visible) {
        static const uintptr_t wc[10] = {80, (uintptr_t)window_proc, 0,0,0,0,0,0, (uintptr_t)L"WXE64D2D", 0};
        uint16_t atom = RegisterClassExW(wc);
        hwnd = CreateWindowExW(0, atom, L"Direct2D", 0x90000000, 0, 0, 256, 160, 0, 0, 0, NULL);
        if (!atom || !hwnd || !(dc = get_dc(hwnd))) return 106;
        if (!test_dwm(hwnd)) return 162;
        // The configured Western ACP must draw the same accented letters,
        // Euro sign and punctuation as the equivalent counted UTF-16 run.
        static const unsigned char ansi[] = {0xe4,0xf6,0xfc,0xdf,0x80,0x84,0x93,0x96,0x85,0};
        static const uint16_t wide[] = {0xe4,0xf6,0xfc,0xdf,0x20ac,0x201e,0x201c,0x2013,0x2026,0};
        uintptr_t canvas = new_dc(dc), sheet = bitmap(dc, 160, 128), prior = select(canvas, sheet);
        if (!canvas || !sheet || !prior) return 2460;
        uintptr_t user = LoadLibraryA("user32.dll");
        int (*size_a)(uintptr_t,const void *,int,int *) = GetProcAddress(gdi,"GetTextExtentPoint32A");
        int (*size_w)(uintptr_t,const void *,int,int *) = GetProcAddress(gdi,"GetTextExtentPoint32W");
        int (*text_a)(uintptr_t,int,int,const void *,int) = GetProcAddress(gdi,"TextOutA");
        int (*text_w)(uintptr_t,int,int,const void *,int) = GetProcAddress(gdi,"TextOutW");
        int (*draw_a)(uintptr_t,const void *,int,int *,unsigned) = GetProcAddress(user,"DrawTextA");
        int (*draw_w)(uintptr_t,const void *,int,int *,unsigned) = GetProcAddress(user,"DrawTextW");
        int a[2], wide_size[2], ra[4] = {0,64,160,96}, rw[4] = {0,96,160,128};
        if (!size_a || !size_w || !text_a || !text_w || !draw_a || !draw_w ||
            !size_a(canvas,ansi,9,a) || !size_w(canvas,wide,9,wide_size) || a[0] != wide_size[0] || a[1] != wide_size[1])
            return 2461;
        if (!text_a(canvas,0,0,ansi,9) || !text_w(canvas,0,32,wide,9) ||
            !draw_a(canvas,ansi,-1,ra,0x820) || !draw_w(canvas,wide,-1,rw,0x820)) return 2462;
        for (int band = 0; band < 128; band += 64) {
            unsigned ink = 0;
            for (int y = band; y < band + 32; ++y)
                for (int x = 0; x < 160; ++x) {
                    unsigned c = pixel(canvas,x,y);
                    if (c != pixel(canvas,x,y+32)) return 2463;
                    ink += c != 0 && c != 0xffffff;
                }
            if (!ink) return 2464;
        }
        typedef int (*Extended)(uintptr_t,int,int,unsigned,const int *,const void *,unsigned,const int *);
        Extended ext_w = GetProcAddress(gdi,"ExtTextOutW"), ext_a = GetProcAddress(gdi,"ExtTextOutA");
        unsigned (*indices)(uintptr_t,const uint16_t *,int,uint16_t *,unsigned) =
            GetProcAddress(gdi,"GetGlyphIndicesW");
        unsigned (*background)(uintptr_t,unsigned) = GetProcAddress(gdi,"SetBkColor");
        int (*bk_mode)(uintptr_t,int) = GetProcAddress(gdi,"SetBkMode");
        int clip[4] = {0,0,100,64}, whole[4] = {0,0,160,128};
        if (!ext_w || !ext_a || !indices || !background || !bk_mode ||
            background(canvas,0x3366aa) == ~0u || !bk_mode(canvas,1) ||
            !ext_w(canvas,0,0,2,whole,0,0,0) || pixel(canvas,159,127) != 0x3366aa) return 2466;
        uintptr_t (*current_object)(uintptr_t,unsigned) = GetProcAddress(gdi,"GetCurrentObject");
        unsigned (*get_text)(uintptr_t) = GetProcAddress(gdi,"GetTextColor");
        unsigned (*get_align)(uintptr_t) = GetProcAddress(gdi,"GetTextAlign");
        unsigned (*get_bg)(uintptr_t) = GetProcAddress(gdi,"GetBkColor");
        int (*get_mode)(uintptr_t) = GetProcAddress(gdi,"GetBkMode");
        if (!current_object || !get_text || !get_align || !get_bg || !get_mode) return 2470;
        uintptr_t selected_font = current_object(canvas,6);
        unsigned text_color = get_text(canvas), alignment = get_align(canvas);
        if (!selected_font || text_color == ~0u || alignment == ~0u) return 2470;
        uint16_t ids[2];
        int advances[] = {50,0,30,0};
        if (indices(canvas,wide,2,ids,0) != 2 ||
            !ext_w(canvas,3,0,0x2014,clip,ids,2,advances) ||
            !ext_a(canvas,3,32,4,clip,ansi,2,advances) ||
            ext_w(canvas,0,0,4,NULL,wide,2,0)) return 2467;
        if (!ext_w(canvas,100,0,4,clip,wide,2,0)) return 2469;
        if (current_object(canvas,6) != selected_font || current_object(canvas,7) != sheet ||
            get_text(canvas) != text_color || get_align(canvas) != alignment ||
            get_bg(canvas) != 0x3366aa || get_mode(canvas) != 1) return 2471;
        // Outside the old clip, draw each character at its explicit advance.
        // Compare both extended runs with these independent TextOutW pixels.
        if (!text_w(canvas,3,64,wide,1) || !text_w(canvas,53,64,wide+1,1)) return 2472;
        unsigned first_ink = 0, second_ink = 0;
        for (int y = 0; y < 32; ++y)
            for (int x = 0; x < 160; ++x) {
                unsigned reference = pixel(canvas,x,y+64);
                if (reference == ~0u || pixel(canvas,x,y) != reference ||
                    pixel(canvas,x,y+32) != reference) return 2473;
                if (x >= 100 && reference != 0x3366aa) return 2474;
                if (reference != 0x3366aa) {
                    if (x < 53) ++first_ink;
                    else ++second_ink;
                }
            }
        if (!first_ink || !second_ink) return 2475;
        int (*mode)(uintptr_t) = GetProcAddress(gdi, "GetGraphicsMode");
        int (*change)(uintptr_t,int) = GetProcAddress(gdi, "SetGraphicsMode");
        int (*get)(uintptr_t,float *) = GetProcAddress(gdi, "GetWorldTransform");
        int (*set)(uintptr_t,const float *) = GetProcAddress(gdi, "SetWorldTransform");
        int (*modify)(uintptr_t,const float *,unsigned) = GetProcAddress(gdi, "ModifyWorldTransform");
        int (*forward)(uintptr_t,int *,int) = GetProcAddress(gdi, "LPtoDP");
        int (*back)(uintptr_t,int *,int) = GetProcAddress(gdi, "DPtoLP");
        int (*save)(uintptr_t) = GetProcAddress(gdi, "SaveDC");
        int (*restore)(uintptr_t,int) = GetProcAddress(gdi, "RestoreDC");
        unsigned (*put)(uintptr_t,int,int,unsigned) = GetProcAddress(gdi, "SetPixel");
        float scale[] = {2,0,0,3,10,20}, move[] = {1,0,0,1,2,3}, transform[6];
        int point[2] = {3,4};
        if (!mode || !change || !set || !get || !modify || !forward || !back ||
            !save || !restore || !put || mode(canvas) != 1 || set(canvas,scale) ||
            change(canvas,2) != 1 || !set(canvas,scale) || change(canvas,1)) return 2481;
        if (!forward(canvas,point,1) || point[0] != 16 || point[1] != 32 ||
            !back(canvas,point,1) || point[0] != 3 || point[1] != 4 ||
            !save(canvas) || !modify(canvas,move,2) || !get(canvas,transform) ||
            transform[4] != 14 || transform[5] != 29 || !restore(canvas,-1)) return 2482;
        if (!modify(canvas,move,3) || put(canvas,3,4,0x552211) != 0x552211 ||
            !modify(canvas,0,1) || change(canvas,1) != 2 ||
            pixel(canvas,18,35) != 0x552211) return 2483;
        if (select(canvas, prior) != sheet || !del(sheet) || !del_dc(canvas)) return 2465;
        D2Window w = {hwnd, 32, 32, 0, 0};
        D2Size s = {256, 160};
        if (D2_FN(f, 14, unsigned, D2Props *, D2Window *, D2Object **)(f, &props, &w, &t) ||
            !t || D2_FN(t, 59, uintptr_t)(t) != hwnd || D2_FN(t, 58, unsigned, D2Size *)(t, &s))
            return 107;
    } else {
        dc = new_dc(0);
        image = bitmap(dc, 80, 64);
        old = select(dc, image);
        if (!dc || !image || !old) return 108;
        props.type = 2;
        if (D2_FN(f, 16, unsigned, D2Props *, D2Object **)(f, &props, &t) != 0x8899000b || t)
            return 109;
        props.type = 1;
        if (D2_FN(f, 16, unsigned, D2Props *, D2Object **)(f, &props, &t) || !t)
            return 110;
        D2_BEGIN(t);
        if (D2_END(t, NULL, NULL) != 0x88990002) return 111;
        int r[] = {8, 8, 72, 56};
        if (D2_FN(t, 57, unsigned, uintptr_t, int *)(t, 0, r) != 0x80070057 ||
            D2_FN(t, 57, unsigned, uintptr_t, int *)(t, dc, r)) return 112;
    }
    D2Size size;
    if (D2_FN(t, 54, D2Size *, D2Size *)(t, &size) != &size ||
        size.width != (visible ? 256u : 64u) || size.height != (visible ? 160u : 48u))
        return 113;
    float red[] = {1,0,0,1}, blue[] = {0,0,1,1}, rect[] = {0,0,48,32};
    float matrix[] = {1,0,0,1,4,4}, clip[] = {0,0,32,28};
    if (D2_FN(t, 8, unsigned, float *, void *, D2Object **)(t, red, NULL, &b) || !b)
        return 114;
    D2_FN(b, 3, void, D2Object **)(b, &copy);
    if (copy != f || D2_DROP(copy) != 3) return 122;
    if (!test_compatible_target(t, b) || pixel(dc,visible ? 1 : 9,visible ? 1 : 9) != 0xff)
        return 2484;
    int tiled = test_bitmap_brush(t, dc, pixel, visible ? 0 : 8);
    if (tiled) return 2490 + tiled;
    if (visible && !test_dwrite_layout(t, b, dc, pixel)) return 233;
    if (D2_END(t, NULL, NULL) != 0x88990001) return 123;
    D2_BEGIN(t);
    D2Object *foreign = NULL;
    if (D2_FN(f, 16, unsigned, D2Props *, D2Object **)(f, &props, &foreign)) return 124;
    D2Object *other_brush = NULL;
    if (D2_FN(foreign, 8, unsigned, float *, void *, D2Object **)(foreign, red, NULL, &other_brush))
        return 125;
    D2_FN(t, 17, void, float *, D2Object *)(t, rect, other_brush);
    if (D2_END(t, NULL, NULL) != 0x88990015 || D2_DROP(other_brush) || D2_DROP(foreign))
        return 126;
    D2_BEGIN(t);
    D2_FN(t, 47, void, float *)(t, blue);
    D2_FN(t, 30, void, float *)(t, matrix);
    D2_FN(t, 45, void, float *, unsigned)(t, clip, 1);
    D2_FN(t, 17, void, float *, D2Object *)(t, rect, b);
    D2_FN(t, 46, void)(t);
    if (D2_END(t, NULL, NULL)) return 115;
    int offset = visible ? 0 : 8;
    if (pixel(dc, offset+15, offset+15) != 0xff ||
        pixel(dc, offset+43, offset+15) != 0xff0000 ||
        pixel(dc, offset+1, offset+1) != 0xff0000 ||
        (!visible && pixel(dc, 1, 1))) return 116;

    D2_BEGIN(t);
    D2_FN(t, 38, void, uint64_t, uint64_t)(t, 123, 456);
    D2_FN(t, 46, void)(t);
    uint64_t a, z;
    if (D2_END(t, &a, &z) != 0x88990016 || a != 123 || z != 456) return 117;
    D2_BEGIN(t);
    D2_FN(b, 4, void, float)(b, .5f);
    float oval[] = {20, 10, 7, 7};
    D2_FN(b, 8, void, float *)(b, blue);
    D2_FN(t, 21, void, float *, D2Object *)(t, oval, b);
    if (D2_END(t, NULL, NULL) || pixel(dc, offset+24, offset+14) != 0x80007f) return 118;
    if (D2_DROP(b) || D2_DROP(t) || D2_DROP(f)) return 119;
    if (visible) {
        if (!DestroyWindow(hwnd)) return 120;
    } else if (select(dc, old) != image || !del(image) || !del_dc(dc)) return 121;
    return 0;
}

#undef D2_FN
#undef D2_DROP
#undef D2_QUERY
#undef D2_BEGIN
#undef D2_END
