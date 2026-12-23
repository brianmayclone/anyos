// SPDX-License-Identifier: MIT
// Win64 WIC via the public proxy and IWICBitmapSource / IWICBitmapLock slots.
#include "windows_stream.h"
IMPORT uintptr_t FindResourceW(uintptr_t, const Unit *, const Unit *);
IMPORT uintptr_t LoadResource(uintptr_t, uintptr_t);
IMPORT unsigned SizeofResource(uintptr_t, uintptr_t);
IMPORT const Unit *LockResource(uintptr_t);
static int test_png_stream(D2Object *factory) {
    static const unsigned decoder_id[] = {0x9edde9e7,0x47ea8dee,0xfae6df99,0xbf44edf2};
    static const unsigned frame_id[] = {0x3b16811b,0x4ec96a43,0x933d13a8,0x40b9130c};
    uintptr_t h = FindResourceW(0,(const Unit *)306,(const Unit *)3);
    const void *png = LockResource(LoadResource(0,h));
    unsigned n = SizeofResource(0,h);
    MemoryStream *stream;
    if (!png || !n || CreateStreamOnHGlobal(NULL,1,&stream) ||
        stream->v->write(stream,png,n,NULL) || stream->v->seek(stream,0,0,NULL)) return 0;
    unsigned (*decode)(D2Object *,MemoryStream *,const void *,unsigned,D2Object **) =
        D2_FN(factory,4,unsigned,MemoryStream *,const void *,unsigned,D2Object **);
    D2Object *decoder, *frame, *q;
    if (!decode(factory,stream,frame_id,0,&decoder) || decoder ||
        decode(factory,stream,NULL,1,&decoder) || stream->v->release(stream) ||
        D2_QUERY(decoder,decoder_id,&q) || q != decoder || D2_DROP(q) != 1) return 0;
    static const unsigned stream_id[] = {0x135ff860,0x4ddf22b7,0x8f21f6b0,0x439a294f};
    D2Object *wic_stream;
    if (D2_FN(factory,14,unsigned,D2Object **)(factory,&wic_stream) ||
        D2_QUERY(wic_stream,stream_id,&q) || q != wic_stream || D2_DROP(q) != 1) return 0;
    unsigned (*init)(D2Object *,const void *,unsigned) =
        D2_FN(wic_stream,16,unsigned,const void *,unsigned);
    unsigned char bytes[4];
    unsigned done = 0;
    MemoryStream *fixed = (MemoryStream *)wic_stream;
    StreamStat stat;
    if (!fixed->v->read(fixed,bytes,1,NULL) || init(wic_stream,bytes,sizeof bytes) ||
        !init(wic_stream,bytes,sizeof bytes) || fixed->v->stat(fixed,&stat,1) || stat.size != 4 ||
        fixed->v->write(fixed,"ABCD",4,&done) || done != 4 || bytes[3] != 'D' ||
        !fixed->v->write(fixed,"X",1,&done) || done ||
        fixed->v->seek(fixed,-1,2,NULL) || fixed->v->read(fixed,bytes,2,&done) != 1 ||
        done != 1 || bytes[0] != 'D' || D2_DROP(wic_stream)) return 0;
    D2Object *other;
    if (D2_FN(factory,14,unsigned,D2Object **)(factory,&wic_stream) ||
        init(wic_stream,png,n) || decode(factory,(MemoryStream *)wic_stream,NULL,0,&other) ||
        D2_DROP(wic_stream) || D2_DROP(other)) return 0;
    unsigned count = 0, format[4];
    unsigned (*get)(D2Object *,unsigned,D2Object **) =
        D2_FN(decoder,13,unsigned,unsigned,D2Object **);
    if (D2_FN(decoder,5,unsigned,unsigned *)(decoder,format) || format[0] != 0x1b7cfaf4 ||
        D2_FN(decoder,12,unsigned,unsigned *)(decoder,&count) || count != 1 ||
        !get(decoder,1,&frame) || frame || get(decoder,0,&frame) || D2_DROP(decoder) ||
        D2_QUERY(frame,frame_id,&q) || q != frame || D2_DROP(q) != 1) return 0;
    unsigned width, height, pixels[4];
    if (D2_FN(frame,3,unsigned,unsigned *,unsigned *)(frame,&width,&height) ||
        width != 2 || height != 2 ||
        D2_FN(frame,7,unsigned,void *,unsigned,unsigned,void *)(frame,NULL,8,16,pixels) ||
        pixels[0] != 0x80403020 || pixels[3] != 0xff123456) return 0;
    static const unsigned pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
    unsigned (*convert)(const void *,D2Object *,D2Object **) =
        GetProcAddress(LoadLibraryA("WindowsCodecs.dll"),"WICConvertBitmapSource");
    if (!convert || convert(pbgra,frame,&q) || D2_DROP(frame) ||
        D2_FN(q,7,unsigned,void *,unsigned,unsigned,void *)(q,NULL,8,16,pixels) ||
        pixels[0] != 0x80201810 || pixels[3] != 0xff123456 || D2_DROP(q)) return 0;
    if (CreateStreamOnHGlobal(NULL,1,&stream) || stream->v->write(stream,png,8,NULL) ||
        stream->v->seek(stream,0,0,NULL) || !decode(factory,stream,NULL,0,&decoder) ||
        decoder || stream->v->release(stream)) return 0;
    return 1;
}

static int test_wic_hbitmap(D2Object *f) {
    uintptr_t gdi = LoadLibraryA("gdi32.dll");
    uintptr_t (*section)(uintptr_t,const void *,unsigned,unsigned **,uintptr_t,unsigned) =
        GetProcAddress(gdi,"CreateDIBSection");
    int (*del)(uintptr_t) = GetProcAddress(gdi,"DeleteObject");
    static const unsigned info[10] = {40,1,2,0x200001};
    unsigned *pixels;
    if (!section || !del) return 0;
    uintptr_t h = section(0,info,0,&pixels,0,0);
    if (!h || !pixels) return 0;
    pixels[0] = 0xff123456;
    pixels[1] = 0x80402010;
    D2Object *b[3], *bad = (void *)1;
    unsigned (*make)(D2Object *,uintptr_t,uintptr_t,unsigned,D2Object **) =
        D2_FN(f,21,unsigned,uintptr_t,uintptr_t,unsigned,D2Object **);
    if (!make(f,h,0,3,&bad) || bad) return 0;
    for (unsigned i = 0; i < 3; ++i)
        if (make(f,h,0,i,b+i)) return 0;
    if (!del(h)) return 0;
    for (unsigned i = 0; i < 3; ++i) {
        unsigned format[4], out[2];
        if (D2_FN(b[i],4,unsigned,unsigned *)(b[i],format) ||
            format[3] >> 24 != (i == 2 ? 14 : 15+i) ||
            D2_FN(b[i],7,unsigned,const void *,unsigned,unsigned,void *)(b[i],NULL,4,8,out) ||
            out[0] != (i == 2 ? 0xff402010 : 0x80402010) || out[1] != 0xff123456 ||
            D2_DROP(b[i])) return 0;
    }
    return 1;
}
// The transforms read their source on demand, so a later change shows up.
static int test_wic_transform(D2Object *f) {
    static const unsigned bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76};
    static const unsigned rgba[] = {0xf5c7ad2d,0x43dd6a8d,0x99a2a8a7,0xe91a2635};
    static const unsigned prgba[] = {0x3cc4a650,0x4d37a527,0x423116a9,0xbaedebc7};
    static const unsigned odd[] = {0x3cc4a650,0x4d37a527,0x423116a9,0};
    static const unsigned pixels[] = {0xff000000,0xff0000ff,0xff00ff00,0xffffffff,
                                      0x80ff4000,0xff102030,0xff000000,0xff000000};
    unsigned out[8], w, h, format[4];
    D2Object *b, *c, *s, *k;
    double x = 7, y = 7;
    if (D2_FN(f,20,unsigned,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **)(
            f,4,2,bgra,16,32,pixels,&b) ||
        D2_FN(b,10,unsigned,double,double)(b,0,0) || D2_FN(b,5,unsigned,double *,double *)(b,&x,&y) || x || y ||
        D2_FN(b,10,unsigned,double,double)(b,-1,0) != 0x80070057) return 0;
#define READ(o, r, stride, size) D2_FN(o,7,unsigned,const int *,unsigned,unsigned,void *)(o,r,stride,size,out)
#define CONVERT(o, from, to) D2_FN(o,8,unsigned,D2Object *,const void *,unsigned,void *,double,unsigned)(o,from,to,0,NULL,0.,0)
    int can = 0, row[] = {0,1,2,1};
    if (D2_FN(f,10,unsigned,D2Object **)(f,&c) || READ(c,NULL,16,32) != 0x88982f0c ||
        CONVERT(c,b,odd) != 0x88982f80 || CONVERT(c,b,prgba) || CONVERT(c,b,rgba) != 0x88982f04 ||
        D2_FN(c,9,unsigned,const void *,const void *,int *)(c,bgra,rgba,&can) || !can ||
        D2_FN(c,4,unsigned,void *)(c,format) || format[0] != prgba[0] || format[3] != prgba[3] ||
        READ(c,row,8,7) != 0x88982f8c || READ(c,row,8,8) || out[0] != 0x80002080 || out[1] != 0xff302010) return 0;
    int clip[] = {1,0,2,2}, bad[] = {3,0,2,2}, second[] = {1,1,1,1};
    if (D2_FN(f,12,unsigned,D2Object **)(f,&k) || !D2_FN(k,8,unsigned,D2Object *,const int *)(k,b,bad) ||
        D2_FN(k,8,unsigned,D2Object *,const int *)(k,b,clip) ||
        D2_FN(k,3,unsigned,unsigned *,unsigned *)(k,&w,&h) || w != 2 || h != 2 || READ(k,NULL,8,16) ||
        out[0] != pixels[1] || out[1] != pixels[2] || out[2] != pixels[5] || READ(k,second,4,4) ||
        out[0] != pixels[6] || D2_DROP(k)) return 0;
#define SCALE(o, w, h, mode) D2_FN(o,8,unsigned,D2Object *,unsigned,unsigned,unsigned)(o,b,w,h,mode)
    // Every mode keeps the size, the averages and flat areas.
    for (unsigned mode = 0; mode < 5; ++mode) {
        if (D2_FN(f,11,unsigned,D2Object **)(f,&s) || !SCALE(s,0,1,mode) || SCALE(s,4,2,mode) ||
            READ(s,NULL,16,32)) return 0;
        for (unsigned i = 0; i < 8; ++i) if (out[i] != pixels[i]) return 0;
        if (D2_DROP(s)) return 0;
    }
    int top[] = {0,0,2,1}, inner[] = {1,0,3,1}, left[] = {0,0,4,1};
    if (D2_FN(f,11,unsigned,D2Object **)(f,&s) || !SCALE(s,2,2,5) || SCALE(s,2,2,3) || READ(s,top,8,8) ||
        out[0] != 0xff000080 || out[1] != 0xff80ff80 || D2_DROP(s)) return 0;
    if (D2_FN(f,11,unsigned,D2Object **)(f,&s) || SCALE(s,8,2,0) || READ(s,inner,12,12) ||
        out[0] != pixels[0] || out[1] != pixels[1] || out[2] != pixels[1] || D2_DROP(s)) return 0;
    if (D2_FN(f,11,unsigned,D2Object **)(f,&s) || SCALE(s,8,2,1) || READ(s,left,16,16) ||
        out[0] != 0xff000000 || out[1] != 0xff000040 || out[2] != 0xff0000bf || out[3] != 0xff0040bf ||
        D2_DROP(s)) return 0;
    return !D2_DROP(c) && !D2_DROP(b);
}
static int test_wic(void) {
    static const unsigned bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76};
    static const unsigned pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
    static const unsigned source[] = {0x120,0x4877a8f2,0x2bfd0aba,0x94fb4566};
    static const unsigned pixels[] = {0x80ff4000,0x00010203,0xcccccccc,0xff123456,0xffffffff};
    uintptr_t dll = LoadLibraryA("WindowsCodecs.dll");
    unsigned (*make)(unsigned,D2Object **) = GetProcAddress(dll,"WICCreateImagingFactory_Proxy");
    unsigned (*convert)(const void *,D2Object *,D2Object **) = GetProcAddress(dll,"WICConvertBitmapSource");
    D2Object *f, *b, *q, *copy, *lock;
    if (!dll || !make || !convert || make(0x236,&f) || !f || !test_png_stream(f) || !test_wic_hbitmap(f) ||
        !test_wic_transform(f)) return 0;
    unsigned (*memory)(D2Object *,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **) =
        D2_FN(f,20,unsigned,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **);
    if (!memory(f,2,2,bgra,12,19,pixels,&b) || b || memory(f,2,2,bgra,12,20,pixels,&b) ||
        D2_QUERY(b,source,&q) || q != b || D2_DROP(q) != 1 || convert(pbgra,b,&copy)) return 0;
    unsigned out[4];
    unsigned (*read)(D2Object *,const int *,unsigned,unsigned,void *) =
        D2_FN(b,7,unsigned,const int *,unsigned,unsigned,void *);
    if (read(copy,NULL,8,15,out) != 0x88982f8c || read(copy,NULL,8,16,out) ||
        out[0] != 0x80802000 || out[1] || out[2] != pixels[3] || out[3] != pixels[4]) return 0;
    int rect[] = {1,0,1,2};
    unsigned bytes, stride, *data;
    if (D2_FN(b,8,unsigned,const int *,unsigned,D2Object **)(b,rect,2,&lock) ||
        D2_FN(lock,4,unsigned,unsigned *)(lock,&stride) || stride != 8 ||
        D2_FN(lock,5,unsigned,unsigned *,unsigned **)(lock,&bytes,&data) ||
        bytes != 12 || data[0] != pixels[1] || data[2] != pixels[4] ||
        read(b,NULL,8,16,out) != 0x88982f0d) return 0;
    *data = 0xffabcdef;
    if (D2_DROP(lock) || read(b,rect,4,8,out) || out[0] != 0xffabcdef || out[1] != pixels[4])
        return 0;
    rect[0] = -1;
    return read(b,rect,4,8,out) == 0x80070057 && !D2_DROP(copy) && !D2_DROP(b) && !D2_DROP(f);
}

// A WIC target holds a bitmap reference, but only owns its write lock
// between BeginDraw and EndDraw. Check the actual premultiplied bytes.
static int test_wic_target(D2Object *factory) {
    static const unsigned pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
    uintptr_t dll = LoadLibraryA("WindowsCodecs.dll");
    unsigned (*make)(unsigned,D2Object **) = GetProcAddress(dll,"WICCreateImagingFactory_Proxy");
    D2Object *wic, *bitmap, *t = (void *)1, *lock;
    if (!make || make(0x236, &wic) ||
        D2_FN(wic,17,unsigned,unsigned,unsigned,const void *,unsigned,D2Object **)(
            wic, 3, 2, pbgra, 2, &bitmap) || D2_DROP(wic)) return 0;
    D2Props props = {1,87,1,96,96,0,0};
    unsigned (*target)(D2Object *,D2Object *,D2Props *,D2Object **) =
        D2_FN(factory,13,unsigned,D2Object *,D2Props *,D2Object **);
    if (!target(factory,NULL,&props,&t) || t || target(factory,bitmap,&props,&t) || !t)
        return 0;
    static const unsigned ctx_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
    D2Object *ctx, *image;
    if (D2_QUERY(t,ctx_id,&ctx) || ctx != t) return 0;
    D2_FN(ctx,75,void,D2Object **)(ctx,&image);
    if (!image || D2_DROP(image) != 1 || D2_DROP(ctx) != 1) return 0;
    unsigned pixels[6];
    unsigned (*read)(D2Object *,const int *,unsigned,unsigned,void *) =
        D2_FN(bitmap,7,unsigned,const int *,unsigned,unsigned,void *);
    // Two triangles meeting at a diagonal must cover each pixel exactly once.
    // The clip removes the final column after translation.
    static const float points[] = {-1,0, 1,0, 1,2, -1,0, -1,2, 1,2};
    static const float transform[] = {1,0,0,1,1,0}, identity[] = {1,0,0,1,0,0};
    static const float clip[] = {0,0,1,2};
    float color[] = {1.f,0.f,0.f,.5f};
    D2Object *mesh, *sink, *solid, *bad;
    if (D2_FN(t,14,unsigned,D2Object **)(t,&mesh) ||
        D2_FN(mesh,4,unsigned,D2Object **)(mesh,&sink) ||
        D2_FN(t,8,unsigned,const float *,void *,D2Object **)(t,color,NULL,&solid)) return 0;
    D2_FN(sink,3,void,const float *,unsigned)(sink,points,1);
    D2_FN(sink,3,void,const float *,unsigned)(sink,points+6,1);
    if (D2_FN(sink,4,unsigned)(sink) || D2_DROP(sink) ||
        !D2_FN(mesh,4,unsigned,D2Object **)(mesh,&bad) || bad) return 0;
    D2_BEGIN(t);
    D2_FN(t,32,void,unsigned)(t,1);
    D2_FN(t,45,void,const float *,unsigned)(t,clip,1);
    D2_FN(t,30,void,const float *)(t,transform);
    D2_FN(t,24,void,D2Object *,D2Object *)(t,mesh,solid);
    D2_FN(t,30,void,const float *)(t,identity);
    D2_FN(t,46,void)(t);
    D2_FN(t,32,void,unsigned)(t,0);
    if (D2_END(t,NULL,NULL) || D2_DROP(mesh) || D2_DROP(solid) ||
        read(bitmap,NULL,12,24,pixels) || pixels[0] != 0x80800000 ||
        pixels[3] != pixels[0] || pixels[1] || pixels[4]) return 0;
    // Build a closed figure including both curve types. Leave a clipped
    // column outside the filled path and verify it directly through WIC.
    D2Object *path;
    static const float outline[] = {2,0}, cubic[] = {2,.5f,2,1.5f,2,2}, quad[] = {1,2,0,2};
    static const float green[] = {0,1,0,1};
    if (D2_FN(factory,10,unsigned,D2Object **)(factory,&path) ||
        D2_FN(path,17,unsigned,D2Object **)(path,&sink)) return 0;
    D2_FN(sink,5,void,uint64_t,unsigned)(sink,0,0);
    D2_FN(sink,6,void,const float *,unsigned)(sink,outline,1);
    D2_FN(sink,11,void,const float *)(sink,cubic);
    D2_FN(sink,12,void,const float *)(sink,quad);
    D2_FN(sink,8,void,unsigned)(sink,1);
    unsigned figures;
    float box[4];
    if (D2_FN(sink,9,unsigned)(sink) || D2_DROP(sink) ||
        D2_FN(path,20,unsigned,unsigned *)(path,&figures) || figures != 1 ||
        D2_FN(path,4,unsigned,const float *,float *)(path,transform,box) ||
        box[0] != 1 || box[1] || box[2] != 3 || box[3] != 2 ||
        D2_FN(t,8,unsigned,const float *,void *,D2Object **)(t,green,NULL,&solid)) return 0;
    D2_BEGIN(t);
    D2_FN(t,45,void,const float *,unsigned)(t,clip,1);
    D2_FN(t,23,void,D2Object *,D2Object *,void *)(t,path,solid,NULL);
    D2_FN(t,46,void)(t);
    if (D2_END(t,NULL,NULL) || D2_DROP(path) || D2_DROP(solid) ||
        read(bitmap,NULL,12,24,pixels) || pixels[0] != 0xff00ff00 ||
        pixels[3] != pixels[0] || pixels[1] || pixels[4]) return 0;
    D2_BEGIN(t);
    D2_FN(t,47,void,const float *)(t,color);
    if (read(bitmap,NULL,12,24,pixels) != 0x88982f0d || D2_END(t,NULL,NULL) ||
        read(bitmap,NULL,12,24,pixels) || pixels[0] != 0x80800000 || pixels[5] != pixels[0])
        return 0;
    unsigned source[5] = {0xff112233,0xff445566,0,0xff123456,0xffabcdef};
    struct { unsigned format, alpha; float x,y; } desc = {87,1,96,96};
    D2Size size = {2,2};
    unsigned (*create)(D2Object *,D2Size,const void *,unsigned,const void *,D2Object **) =
        D2_FN(t,4,unsigned,D2Size,const void *,unsigned,const void *,D2Object **);
    if (!create(t,size,source,4,&desc,&image) || image ||
        create(t,size,source,12,&desc,&image) || !image) return 0;
    source[0] = 0;
    D2Object *peer;
    if (target(factory,bitmap,&props,&peer)) return 0;
    D2_BEGIN(peer);
    D2_FN(peer,26,void,D2Object *,void *,float,unsigned,void *)(peer,image,NULL,1.f,0,NULL);
    if (D2_END(peer,NULL,NULL) || D2_DROP(peer) || D2_DROP(image) || read(bitmap,NULL,12,24,pixels) ||
        pixels[0] != 0xff112233 || pixels[1] != source[1] || pixels[2] != 0x80800000 ||
        pixels[3] != source[3] || pixels[4] != source[4]) return 0;
    // RGBA data from memory, from WIC and from an update has the same colors.
    static const unsigned prgba[] = {0x3cc4a650,0x4d37a527,0x423116a9,0xbaedebc7};
    const unsigned swapped[] = {0xff332211,0xff665544,0,0xff563412,0xffefcdab,0};
    unsigned layout[2], saved[6], *line;
    D2Object *from_wic, *rgba;
    for (unsigned i = 0; i < 6; ++i) saved[i] = pixels[i];
    desc.format = 28;
    if (make(0x236,&wic) || D2_FN(wic,20,unsigned,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **)(
            wic,2,2,prgba,12,24,swapped,&rgba) || create(t,size,swapped,12,&desc,&image) ||
        D2_FN(t,5,unsigned,D2Object *,void *,D2Object **)(t,rgba,NULL,&from_wic) ||
        !target(factory,rgba,&props,&peer) || peer || D2_DROP(rgba) || D2_DROP(wic)) return 0;
    D2_FN(from_wic,6,void *,unsigned *)(from_wic,layout);
    if (layout[0] != 28 || layout[1] != 1) return 0;
    for (unsigned i = 0; i < 3; ++i) {
        const unsigned corner[] = {0,0,1,1}, next = 0x80102030;
        if (i == 2 && D2_FN(image,10,unsigned,const void *,const void *,unsigned)(image,corner,&next,4)) return 0;
        D2_BEGIN(t);
        D2_FN(t,47,void,const float *)(t,NULL);
        D2_FN(t,26,void,D2Object *,void *,float,unsigned,void *)(t,i == 1 ? from_wic : image,NULL,1.f,0,NULL);
        if (D2_END(t,NULL,NULL) || read(bitmap,NULL,12,24,pixels) ||
            pixels[0] != (i == 2 ? 0x80302010 : 0xff112233) || pixels[1] != 0xff445566 ||
            pixels[3] != 0xff123456 || pixels[4] != 0xffabcdef) return 0;
    }
    if (D2_DROP(image) || D2_DROP(from_wic) ||
        D2_FN(bitmap,8,unsigned,const int *,unsigned,D2Object **)(bitmap,NULL,2,&lock) ||
        D2_FN(lock,5,unsigned,unsigned *,unsigned **)(lock,layout,&line)) return 0;
    for (unsigned i = 0; i < 6; ++i) line[i] = saved[i];
    D2_DROP(lock);
    // Import both classic and device-context snapshots. Clearing the WIC
    // target afterwards must leave each independently owned image intact.
    D2Object *old, *modern, *memory;
    struct { unsigned format, alpha; float x,y; unsigned options; void *color; }
        props1 = {87,1,96,96,0,NULL};
    if (D2_FN(t,5,unsigned,D2Object *,void *,D2Object **)(t,bitmap,NULL,&old) ||
        D2_FN(t,58,unsigned,D2Object *,void *,D2Object **)(t,bitmap,&props1,&modern)) return 0;
    props1.options = 1;
    if (D2_FN(t,57,unsigned,D2Size,const void *,unsigned,void *,D2Object **)(
            t,size,source,12,&props1,&memory) || D2_FN(memory,12,unsigned)(memory) != 1)
        return 0;
    props1.options = 4;
    if (!D2_FN(t,58,unsigned,D2Object *,void *,D2Object **)(t,bitmap,&props1,&image) || image)
        return 0;
    D2_BEGIN(t);
    D2_FN(t,47,void,const float *)(t,NULL);
    const float top[] = {0,0,3,1}, bottom[] = {0,1,3,2}, offset[] = {0,1};
    D2_FN(t,83,void,D2Object *,void *,const float *,unsigned,unsigned)(t,old,NULL,top,0,0);
    D2_FN(t,83,void,D2Object *,const float *,const float *,unsigned,unsigned)(
        t,modern,offset,bottom,0,0);
    if (D2_END(t,NULL,NULL) || read(bitmap,NULL,12,24,pixels) || pixels[0] != 0xff112233 ||
        pixels[1] != source[1] || pixels[2] != 0x80800000 || pixels[3] != source[3] ||
        pixels[4] != source[4] || pixels[5] != 0x80800000 ||
        D2_DROP(memory) || D2_DROP(old) || D2_DROP(modern)) return 0;
    if (D2_FN(bitmap,8,unsigned,const int *,unsigned,D2Object **)(bitmap,NULL,1,&lock)) return 0;
    D2_BEGIN(t);
    if (D2_END(t,NULL,NULL) != 0x88982f0d || D2_DROP(lock)) return 0;
    D2_BEGIN(t);
    if (D2_DROP(t) || read(bitmap,NULL,12,24,pixels) || D2_DROP(bitmap)) return 0;

    // The full 2048x2049 backing store exceeds a single compute grid.
    // The clip spans only 128 rows and leaves neighboring pixels intact.
    if (make(0x236, &wic) ||
        D2_FN(wic,17,unsigned,unsigned,unsigned,const void *,unsigned,D2Object **)(
            wic,2048,2049,pbgra,2,&bitmap) || D2_DROP(wic)) return 0;
    props.type = 0;
    if (target(factory,bitmap,&props,&t)) return 0;
    static const float strip[] = {7,1920,135,2048};
    D2_BEGIN(t);
    D2_FN(t,45,void,const float *,unsigned)(t,strip,1);
    D2_FN(t,47,void,const float *)(t,green);
    D2_FN(t,46,void)(t);
    int before[] = {6,1919,2,2}, after[] = {134,2047,2,2};
    if (D2_END(t,NULL,NULL) || read(bitmap,before,8,16,pixels) ||
        pixels[0] || pixels[1] || pixels[2] || pixels[3] != 0xff00ff00 ||
        read(bitmap,after,8,16,pixels) || pixels[0] != 0xff00ff00 ||
        pixels[1] || pixels[2] || pixels[3] || D2_DROP(t) || D2_DROP(bitmap)) return 0;
    return 1;
}
