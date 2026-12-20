// SPDX-License-Identifier: MIT
// Static SVG documents use the native UI host's SVG parser and rasterizer.
// The stream never crosses the process boundary. Both transfers are limited
// to the WXE command capacity and drawing uses ordinary D2D bitmap blending.
#pragma once
IMPORT unsigned WxeSvgRender(const void *, unsigned, Size, Pixel *);
enum { SVG_CAP = 65536 };

static Hr svg_resize(SvgDocument *doc, Point viewport) {
    if (!(viewport.x > 0 && viewport.x <= MAX_EDGE &&
          viewport.y > 0 && viewport.y <= MAX_EDGE)) return BAD_ARG;
    Size size = {(unsigned)viewport.x,(unsigned)viewport.y};
    size.w += size.w < viewport.x;
    size.h += size.h < viewport.y;
    unsigned count = size.w * size.h;
    if (count > SVG_CAP / sizeof(Pixel)) return UNSUPPORTED;
    Pixel *pixels = HeapAlloc(GetProcessHeap(), 0, count * sizeof(Pixel));
    if (!pixels) return NO_MEMORY;
    if (!WxeSvgRender(doc->xml, doc->length, size, pixels)) {
        HeapFree(GetProcessHeap(), 0, pixels);
        return BAD_FORMAT;
    }
    // libsvg returns straight ARGB. D2D bitmap colors are premultiplied.
    for (unsigned i = 0; i < count; ++i) {
        Pixel c = pixels[i];
        unsigned a = c >> 24;
        Pixel result = a << 24;
        for (unsigned n = 0; n < 24; n += 8)
            result |= ((((c >> n) & 255) * a + 127) / 255) << n;
        pixels[i] = result;
    }
    LOCK(doc->base.owner);
    if (doc->pixels) HeapFree(GetProcessHeap(), 0, doc->pixels);
    doc->viewport = viewport;
    doc->size = size;
    doc->pixels = pixels;
    return 0;
}
// MSVC member functions returning a struct also return its hidden address in RAX.
static Point *svg_viewport(SvgDocument *doc, Point *out) {
    LOCK(doc->base.owner);
    if (out) *out = doc->viewport;
    return out;
}
static void svg_root(SvgDocument *doc, void **out) {
    (void)doc;
    if (out) *out = NULL;
}
static const void *const svg_methods[] = {
    query, retain, release, get_factory, svg_resize, svg_viewport,
    no_effect, svg_root, no_effect, no_effect, no_effect, no_effect, no_effect, no_effect, no_effect
};
static Hr svg_create(Target *ctx, WicObject *stream, Point viewport, SvgDocument **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!stream) return UNSUPPORTED;
    // Read from the current IStream position, including short reads.
    SvgDocument *doc = create(ctx->base.owner, svg_methods, sizeof *doc + SVG_CAP + 1);
    if (!doc) return NO_MEMORY;
    Hr hr = 0;
    for (;;) {
        unsigned got = 0, left = SVG_CAP + 1 - doc->length;
        typedef Hr (*Read)(WicObject *, void *, unsigned, unsigned *);
        hr = ((Read)stream->methods[3])(stream,doc->xml+doc->length,left,&got);
        if (hr > 1) break;
        if (got >= left) { hr = UNSUPPORTED; break; }
        doc->length += got;
        if (hr || !got) {
            hr = doc->length ? svg_resize(doc,viewport) : BAD_FORMAT;
            break;
        }
    }
    if (hr) release(&doc->base);
    else *out = doc;
    return hr;
}
static void svg_draw(Target *ctx, SvgDocument *doc) {
    LOCK(ctx->base.owner);
    if (!doc || doc->base.methods != svg_methods) { fail(ctx,BAD_ARG); return; }
    if (doc->base.owner != ctx->base.owner) { fail(ctx,WRONG_DOMAIN); return; }
    BitmapDesc desc = {{BGRA8,PREMULTIPLIED},{96,96}};
    Target *image = NULL;
    Hr hr = bitmap_from_memory(ctx, doc->size, (const uint8_t *)doc->pixels, doc->size.w * 4, &desc, &image);
    if (hr) { fail(ctx,hr); return; }
    Box dst = {0,0,doc->viewport.x,doc->viewport.y};
    draw_bitmap(ctx,image,&dst,1,1,NULL);
    release(&image->base);
}
