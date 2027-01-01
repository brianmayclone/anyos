// SPDX-License-Identifier: MIT
// Exercise IDWriteFactory and IDWriteTextFormat through the public Win64 ABI.
#include "windows_uniscribe.h"
typedef struct { int n, stop, valid; } FamilyProbe;
static int inspect_family(const uint8_t *font, const uint8_t *metrics, unsigned type, FamilyProbe *p) {
    p->n++;
    if (type != 4 || font[28] != 'I' || font[36] != 'r' || font[38] ||
        font[92] != 'I' || font[220] != 'R' || !font[284] ||
        font[23] != metrics[56] || *(const uint16_t *)(metrics + 46) < 0x20ac ||
        *(const unsigned *)(metrics + 64) != 2048 || !(metrics[92] & 1))
        p->valid = 0;
    return p->stop ? 0 : 7;
}
static int test_font_families(uintptr_t dc, uintptr_t dll) {
    int (*enumerate)(uintptr_t,void *,void *,FamilyProbe *,unsigned) =
        GetProcAddress(dll,"EnumFontFamiliesExW");
    uint8_t query[92];
    for (unsigned j=0; j<sizeof query; ++j) query[j] = 0;
    FamilyProbe p = {0,0,1};
    query[23] = 1;
    // Check Inter by name. The complete system list is compared with
    // DirectWrite in windows_dwrite_families.c.
    if (!enumerate) return 0;
    const uint16_t lower[] = {'i','n','t','e','r',0};
    __builtin_memcpy(query+28,lower,sizeof lower);
    if (enumerate(dc,query,inspect_family,&p,0) != 7 || p.n != 7) return 0;
    p.stop = 1;
    if (enumerate(dc,query,inspect_family,&p,0) || p.n != 8) return 0;
    p.stop = 0;
    query[23] = 204;
    if (enumerate(dc,query,inspect_family,&p,0) != 7 || p.n != 9) return 0;
    query[28] = 'Z';
    enumerate(dc,query,inspect_family,&p,0);
    return p.n == 9 && p.valid;
}
static int test_gdi_glyphs(uintptr_t dc, uint16_t a, int advance) {
    uintptr_t dll = LoadLibraryA("gdi32.dll");
    unsigned (*indices)(uintptr_t,const uint16_t *,int,uint16_t *,unsigned) =
        GetProcAddress(dll, "GetGlyphIndicesW");
    int (*abc)(uintptr_t,unsigned,unsigned,void *) = GetProcAddress(dll, "GetCharABCWidthsW");
    int (*indexed)(uintptr_t,unsigned,unsigned,const uint16_t *,void *) =
        GetProcAddress(dll, "GetCharABCWidthsI");
    int (*metrics)(uintptr_t,void *) = GetProcAddress(dll, "GetTextMetricsW");
    const uint16_t text[] = {'A', 'B', 0xffff};
    uint16_t ids[4] = {0, 0, 0, 77};
    int w[7], i[7], m[16];
    w[6] = i[6] = 77;
    if (!indices || !abc || !indexed || !metrics || !metrics(dc, m) ||
        !test_font_families(dc,dll) || ((uint16_t *)m)[23] < 0x20ac ||
        indices(dc,text,3,ids,1) != 3 || ids[0] != a || !ids[1] ||
        ids[2] != 0xffff || ids[3] != 77 || indices(dc,text,3,ids,0) != 3 || ids[2] ||
        indices(0,text,3,ids,0) != ~0u || indices(dc,text,-1,ids,0) != ~0u ||
        !abc(dc,'A','B',w) || !indexed(dc,0,2,ids,i) || w[6] != 77 || i[6] != 77 ||
        w[1] <= 0 || w[0]+w[1]+w[2] != (advance*(m[0]-m[3])+1024)/2048) return 0;
    for (unsigned j = 0; j < 6; ++j) if (w[j] != i[j]) return 0;
    return indexed(dc,a,1,NULL,i) && i[0] == w[0] && i[1] == w[1] && i[2] == w[2] &&
           !indexed(dc,0xffff,1,NULL,i) && !abc(dc,'B','A',w);
}
typedef struct {
    D2Object base;
    unsigned refs, cursor;
    D2Object *factory, *loader;
    const void *key;
    unsigned bytes;
} DwTestLoader;
static unsigned dw_test_add(DwTestLoader *it) { return ++it->refs; }
static unsigned dw_test_drop(DwTestLoader *it) { return --it->refs; }
static unsigned dw_test_move(DwTestLoader *it, int *more) {
    *more = !it->cursor++;
    return 0;
}
static unsigned dw_test_current(DwTestLoader *it, D2Object **file) {
    return D2_FN(it->factory,8,unsigned,const void *,unsigned,D2Object *,D2Object **)
        (it->factory,it->key,it->bytes,it->loader,file);
}
static unsigned dw_test_enum(DwTestLoader *loader, D2Object *factory, const unsigned *key,
                             unsigned bytes, D2Object **out) {
    static void *methods[] = {0,dw_test_add,dw_test_drop,dw_test_move,dw_test_current};
    static DwTestLoader it;
    if (it.refs || factory != loader->factory || bytes != 4 || *key != 123) return 0x80070057;
    it.base.v = methods;
    it.refs = 1;
    it.cursor = 0;
    it.factory = factory;
    it.key = loader->key;
    it.bytes = loader->bytes;
    it.loader = loader->loader;
    *out = &it.base;
    return 0;
}
static int dw_test_custom(D2Object *factory, D2Object *loader, const void *key, unsigned bytes) {
    static void *methods[] = {0,dw_test_add,dw_test_drop,dw_test_enum};
    static DwTestLoader test;
    test.base.v = methods;
    test.refs = 1;
    test.factory = factory;
    test.loader = loader;
    test.key = key;
    test.bytes = bytes;
    unsigned id = 123;
    D2Object *fonts;
    unsigned (*load)(D2Object *,D2Object *,const void *,unsigned,D2Object **) =
        D2_FN(factory,4,unsigned,D2Object *,const void *,unsigned,D2Object **);
    if (!load(factory,&test.base,&id,4,&fonts) ||
        D2_FN(factory,5,unsigned,D2Object *)(factory,&test.base) || test.refs != 2 ||
        !D2_FN(factory,5,unsigned,D2Object *)(factory,&test.base) || test.refs != 2 ||
        !load(factory,&test.base,&id,4,&fonts) ||
        D2_FN(factory,13,unsigned,D2Object *)(factory,loader) ||
        load(factory,&test.base,&id,4,&fonts) || !fonts ||
        D2_FN(fonts,3,unsigned)(fonts) != 1) return 0;
    D2_DROP(fonts);
    return !D2_FN(factory,14,unsigned,D2Object *)(factory,loader) &&
           !D2_FN(factory,6,unsigned,D2Object *)(factory,&test.base) && test.refs == 1;
}
static int test_dw_file(D2Object *factory, D2Object *face) {
    const unsigned local_id[] = {0xb2d9f3ec,0x4a11c9fe,0x62d8eca2,0xa2c0f708};
    static const uint16_t expected[] = L"C:\\Windows\\Fonts\\wxe-inter.ttf";
    uint16_t path[64];
    D2Object *file, *loader, *local, *stream;
    unsigned n = 0, bytes, len, type, kind;
    int supported;
    const void *key;
    if (D2_FN(face,4,unsigned,unsigned *,void *)(face,&n,NULL) || n != 1 ||
        D2_FN(face,4,unsigned,unsigned *,D2Object **)(face,&n,&file) || !file ||
        D2_FN(file,5,unsigned,int *,unsigned *,unsigned *,unsigned *)(file,&supported,&type,&kind,&n) ||
        !supported || type != 2 || kind != 1 || n != 1 ||
        D2_FN(file,3,unsigned,const void **,unsigned *)(file,&key,&bytes) || !key || !bytes ||
        D2_FN(file,4,unsigned,D2Object **)(file,&loader) || !loader ||
        D2_QUERY(loader,local_id,&local) || local != loader ||
        !D2_FN(local,4,unsigned,const void *,unsigned,unsigned *)(local,key,bytes-1,&len) ||
        D2_FN(local,4,unsigned,const void *,unsigned,unsigned *)(local,key,bytes,&len) ||
        len + 1 != sizeof expected / sizeof *expected ||
        D2_FN(local,5,unsigned,const void *,unsigned,uint16_t *,unsigned)(local,key,bytes,path,len)
            != 0x8007007a ||
        D2_FN(local,5,unsigned,const void *,unsigned,uint16_t *,unsigned)(local,key,bytes,path,len+1))
        return 0;
    for (unsigned j = 0; j <= len; ++j) if (path[j] != expected[j]) return 0;
    uint64_t size;
    const unsigned char *data;
    void *ctx;
    if (D2_FN(loader,3,unsigned,const void *,unsigned,D2Object **)(loader,key,bytes,&stream) ||
        !stream || D2_FN(stream,5,unsigned,uint64_t *)(stream,&size) || size < 12 ||
        !D2_FN(stream,3,unsigned,const void **,uint64_t,uint64_t,void **)
            (stream,(const void **)&data,size,1,&ctx) || data || ctx ||
        D2_FN(stream,3,unsigned,const void **,uint64_t,uint64_t,void **)
            (stream,(const void **)&data,0,12,&ctx) || !data || !ctx ||
        data[0] || data[1] != 1 || data[2] || data[3]) return 0;
    D2_FN(stream,4,void,void *)(stream,ctx);
    D2_DROP(stream);
    if (!dw_test_custom(factory,loader,key,bytes)) return 0;
    D2_DROP(local);
    D2_DROP(loader);
    D2_DROP(file);
    return 1;
}
typedef struct { float x, y; } DwTestPoint;
typedef struct {
    D2Object base;
    unsigned winding, begin, end, lines, curves;
    DwTestPoint first;
} DwTestSink;
static void dw_test_fill(DwTestSink *s, unsigned fill) { s->winding = fill; }
static void dw_test_begin(DwTestSink *s, DwTestPoint p, unsigned mode) {
    if (!s->begin) s->first = p;
    if (!mode) s->begin++;
}
static void dw_test_lines(DwTestSink *s, const DwTestPoint *p, unsigned n) {
    if (p) s->lines += n;
}
static void dw_test_curves(DwTestSink *s, const DwTestPoint *p, unsigned n) {
    if (p) s->curves += n;
}
static void dw_test_end(DwTestSink *s, unsigned closed) { if (closed) s->end++; }
static int test_dw_outline(D2Object *face) {
    static void *methods[] = {0,0,0,dw_test_fill,0,dw_test_begin,dw_test_lines,dw_test_curves,dw_test_end};
    static DwTestSink sink;
    sink.base.v = methods;
    const unsigned chars[] = {'A','S'};
    uint16_t ids[2];
    if (D2_FN(face,11,unsigned,const unsigned *,unsigned,uint16_t *)(face,chars,2,ids)) return 0;
    unsigned (*outline)(D2Object *,float,const uint16_t *,const float *,const DwTestPoint *,
                        unsigned,int,int,DwTestSink *) =
        D2_FN(face,14,unsigned,float,const uint16_t *,const float *,const DwTestPoint *,
              unsigned,int,int,DwTestSink *);
    if (outline(face,32,ids,NULL,NULL,2,0,0,&sink) || sink.winding != 1 || !sink.begin ||
        sink.begin != sink.end || !sink.lines || !sink.curves) return 0;
    DwTestPoint first = sink.first, offset = {4,2};
    sink.begin = sink.end = 0;
    if (outline(face,16,ids,NULL,&offset,1,0,0,&sink) || !sink.begin || sink.begin != sink.end ||
        sink.first.x != first.x * .5f + 4 || sink.first.y != first.y * .5f - 2) return 0;
    ids[0] = 0xffff;
    return outline(face,16,ids,NULL,NULL,1,0,0,&sink) == 0x80070057;
}
// IDWriteGlyphRunAnalysis: bi-level, grayscale and three samples per pixel
// describe the same shape.
static int test_dw_raster(D2Object *f, D2Object *face) {
    typedef struct { D2Object *face; float size; unsigned count; const uint16_t *ids;
                     const float *advances; const void *offsets; int sideways; unsigned level; } Run;
    static const unsigned id[] = {0x7d97dbf7,0x42d4e085,0x886ae381,0x18d1de3b};
    static uint8_t texture[3 * 96 * 96], part[3 * 96 * 96];
    const unsigned text[] = {'O', 'g'};
    uint16_t ids[2];
    if (D2_FN(face,11,unsigned,const unsigned *,unsigned,uint16_t *)(face,text,2,ids)) return 0;
    static Run run;
    run.face = face; run.size = 32; run.count = 2; run.ids = ids;
    D2Object *a, *copy;
    int box[4], first[4];
    static int sums[3];
#define DW_ANALYZE(mode, scale, x) D2_FN(f,23,unsigned,const Run *,float,const float *,unsigned,unsigned,\
        float,float,D2Object **)(f,&run,scale,NULL,mode,0,x,40,&a)
#define DW_BOX(type, r) D2_FN(a,3,unsigned,unsigned,int *)(a,type,r)
#define DW_FILL(type, r, out, n) D2_FN(a,4,unsigned,unsigned,const int *,uint8_t *,unsigned)(a,type,r,out,n)
    if (DW_ANALYZE(0,1,8) != 0x80070057 || a || DW_ANALYZE(6,1,8) != 0x80070057 ||
        DW_ANALYZE(5,0,8) != 0x80070057) return 0;
    for (unsigned kind = 0; kind < 3; kind++) { // three samples, grayscale, bi-level
        unsigned type = !kind, bytes = kind ? 1 : 3;
        if (kind == 1 ? D2_FN(f,30,unsigned,const Run *,const float *,unsigned,unsigned,unsigned,unsigned,
                              float,float,D2Object **)(f,&run,NULL,5,0,0,1,8,40,&a) : DW_ANALYZE(kind ? 1 : 5,1,8))
            return 0;
        if (D2_QUERY(a,id,&copy) || copy != a || D2_DROP(copy) != 1 ||
            DW_BOX(!type,box) || box[0] != box[2] || DW_BOX(type,box) ||
            box[0] < 7 || box[2] > 60 || box[0] >= box[2] || box[1] < 10 || box[1] >= 24 ||
            box[3] <= 42 || box[3] > 60) return 0;
        unsigned w = (unsigned)(box[2]-box[0]), h = (unsigned)(box[3]-box[1]), n = w*h*bytes;
        if (DW_FILL(type,box,texture,n-1) != 0x8007007a || DW_FILL(type,box,texture,n)) return 0;
        for (unsigned i = 0; i < n; i++) {
            sums[kind] += texture[i];
            if (kind == 2 && texture[i] && texture[i] != 255) return 0;
        }
        sums[kind] /= (int)bytes;
        // A larger rectangle holds the same pixels and zeros around them.
        int wide[4] = {box[0]-3, box[1]-2, box[2]+4, box[3]+1};
        unsigned stride = (w+7)*bytes;
        for (unsigned i = 0; i < sizeof part; i++) ((volatile uint8_t *)part)[i] = 1;
        if (DW_FILL(type,wide,part,sizeof part) || part[0] || part[stride*(h+3)-1]) return 0;
        for (unsigned y = 0; y < h; y++)
            for (unsigned x = 0; x < w*bytes; x++)
                if (part[(y+2)*stride + 3*bytes + x] != texture[y*w*bytes + x]) return 0;
        for (unsigned i = 0; i < 4; i++) if (kind == 1) first[i] = box[i];
        if (D2_DROP(a)) return 0;
    }
    // Hole of the O: about a third of its box is covered, not all of it.
    int area = (first[2]-first[0]) * (first[3]-first[1]) * 255;
    if (sums[1] < area/8 || sums[1] > area/2) return 0;
    for (unsigned i = 0; i < 3; i += 2) {
        int d = sums[i] - sums[1];
        if (d > sums[1]/12 || d < -sums[1]/12) return 0;
    }
    if (DW_ANALYZE(5,2,8) || DW_BOX(1,box) || box[2]-box[0] < 2*(first[2]-first[0])-4 || D2_DROP(a)) return 0;
    run.count = 0;
    if (DW_ANALYZE(5,1,8) || DW_BOX(1,box) || box[0] != box[2]) return 0;
#undef DW_ANALYZE
#undef DW_BOX
#undef DW_FILL
    return !D2_DROP(a);
}
static int test_dwrite_services(D2Object *f) {
    static const unsigned analyzer1[] = {0x80dad800,0x4e83e21f,0xccbfce96,0x7cdb00e5};
    D2Object *gdi, *target, *analyzer, *copy;
    D2Object *fonts, *family, *names;
    unsigned index, len;
    int exists;
    uint16_t name[7];
    if (D2_FN(f,3,unsigned,D2Object **,int)(f,&fonts,0) || !fonts ||
        D2_FN(fonts,3,unsigned)(fonts) < 1 ||
        D2_FN(fonts,5,unsigned,const void *,unsigned *,int *)(fonts,L"Sans",&index,&exists) ||
        index || !exists ||
        D2_FN(fonts,5,unsigned,const void *,unsigned *,int *)(fonts,L"iNTER",&index,&exists) ||
        index || !exists ||
        D2_FN(fonts,4,unsigned,unsigned,D2Object **)(fonts,index,&family) || !family ||
        D2_FN(family,6,unsigned,D2Object **)(family,&names) || !names ||
        D2_FN(names,7,unsigned,unsigned,unsigned *)(names,0,&len) || len != 5 ||
        D2_FN(names,8,unsigned,unsigned,void *,unsigned)(names,0,name,5) != 0x8007007a ||
        D2_FN(names,8,unsigned,unsigned,void *,unsigned)(names,0,name,6) ||
        name[0] != 'I' || name[4] != 'r' || name[5] ||
        D2_FN(fonts,5,unsigned,const void *,unsigned *,int *)(fonts,L"Missing",&index,&exists) ||
        exists || index != UINT32_MAX) return 0;
    D2Object *font, *info;
    int16_t metrics[10];
    if (D2_FN(family,5,unsigned,unsigned,D2Object **)(family,0,&font) || !font ||
        D2_FN(font,4,unsigned)(font) != 400 ||
        D2_FN(font,9,unsigned,unsigned,D2Object **,int *)(font,11,&info,&exists) ||
        !exists || info != names) return 0;
    D2_DROP(info);
    D2_FN(font,11,void,void *)(font,metrics);
    if (metrics[0] != 2048 || metrics[1] != 1984 || metrics[2] != 494) return 0;
    D2_DROP(font);
    D2_DROP(names);
    D2_DROP(family);
    D2_DROP(fonts);
    unsigned size[2];
    float matrix[6];
    if (D2_FN(f,17,unsigned,D2Object **)(f,&gdi) || !gdi ||
        D2_FN(gdi,7,unsigned,uintptr_t,unsigned,unsigned,D2Object **)(gdi,0,20,10,&target) ||
        !target || !D2_FN(target,4,uintptr_t)(target) ||
        D2_FN(target,9,unsigned,void *)(target,size) || size[0] != 20 || size[1] != 10 ||
        D2_FN(target,10,unsigned,unsigned,unsigned)(target,32,8) ||
        D2_FN(target,9,unsigned,void *)(target,size) || size[0] != 32 || size[1] != 8) return 0;
    D2Object *face = (void *)1;
    const unsigned face_id[] = {0x5f49804d,0x4d437024,0x59d2a9bf,0x4938f584};
    uintptr_t dc = D2_FN(target,4,uintptr_t)(target);
    if (!test_uniscribe(dc)) return 0;
    if (D2_FN(gdi,6,unsigned,uintptr_t,D2Object **)(gdi,0,&face) != 0x80070057 || face ||
        D2_FN(gdi,6,unsigned,uintptr_t,D2Object **)(gdi,dc,&face) || !face ||
        D2_QUERY(face,face_id,&copy) || copy != face || D2_DROP(copy) != 2 ||
        D2_FN(face,3,unsigned)(face) != 1 || !D2_FN(face,9,uint16_t)(face)) return 0;
    if (!test_dw_file(f,face) || !test_dw_outline(face) || !test_dw_raster(f,face)) return 0;
    const unsigned chars[] = {'A',0x110000};
    uint16_t ids[2];
    int glyph[7];
    if (D2_FN(face,11,unsigned,const unsigned *,unsigned,uint16_t *)(face,chars,2,ids) ||
        !ids[0] || ids[1] ||
        D2_FN(face,10,unsigned,const uint16_t *,unsigned,int *,int)(face,ids,1,glyph,0) ||
        // The installed face has glyph A bounds (52, 0) to (1361, 1490).
        glyph[1] - glyph[0] - glyph[2] != 1309 || glyph[3] != 494 ||
        glyph[4] - glyph[3] - glyph[5] != 1490 || glyph[6] != 1984 || !test_gdi_glyphs(dc, ids[0], glyph[1]) ||
        D2_DROP(target)) return 0;
    const unsigned char *table;
    void *ctx;
    if (D2_FN(face,12,unsigned,unsigned,const unsigned char **,unsigned *,void **,int *)
            (face,0x64616568,&table,&len,&ctx,&exists) || !exists || len != 54 ||
        !table || table[18] != 8 || table[19]) return 0;
    D2_FN(face,13,void,void *)(face,ctx);
    if (D2_DROP(face) != 1) return 0;
    D2_DROP(gdi);
    if (D2_FN(f,21,unsigned,D2Object **)(f,&analyzer) || !analyzer ||
        D2_QUERY(analyzer,analyzer1,&copy) || copy != analyzer || D2_DROP(copy) != 1 ||
        D2_FN(analyzer,13,unsigned,unsigned,int,float *)(analyzer,1,0,matrix) ||
        matrix[0] != 0 || matrix[1] != 1 || matrix[2] != -1 || matrix[3] != 0 ||
        D2_FN(analyzer,13,unsigned,unsigned,int,float *)(analyzer,4,0,matrix) != 0x80070057)
        return 0;
    return D2_DROP(analyzer) == 0;
}

static unsigned dw_run_text(D2Object *source, unsigned pos, const uint16_t **text, unsigned *n) {
    (void)source;
    static const uint16_t run[] = {'A', 'B', 0xdbff, 0xdfff};
    if (pos >= 4) return 0x80070057;
    *text = run + pos;
    *n = 4 - pos;
    return 0;
}
static int test_dw_factory3(D2Object *base) {
    static const unsigned factory2[] = {0x0439fc60,0x4994ca44,0x9a3aee8d,0xec32b7f7};
    static const unsigned factory3[] = {0x9a1b41c3,0x466ad3bb,0x67fefc87,0x653b6a55};
    D2Object *f, *f2, *collection, *fonts, *set, *again, *family, *fallback, *font;
    if (D2_QUERY(base, factory2, &f2) || f2 != base ||
        D2_QUERY(f2, factory3, &f) || f != base ||
        D2_FN(f, 3, unsigned, D2Object **, int)(f, &collection, 0) ||
        D2_FN(f, 38, unsigned, int, D2Object **, int)(f, 0, &fonts, 1) || collection != fonts ||
        D2_FN(f, 35, unsigned, D2Object **)(f, &set) || D2_FN(set, 3, unsigned)(set) != 1 ||
        D2_FN(f, 37, unsigned, D2Object *, D2Object **)(f, set, &again) || again != collection ||
        D2_FN(fonts, 8, unsigned, unsigned, D2Object **)(fonts, 0, &family) ||
        D2_FN(family, 9, unsigned, unsigned)(family, 0) != 2 ||
        D2_FN(f2, 26, unsigned, D2Object **)(f2, &fallback)) return 0;
    void *methods[] = {0, 0, 0, dw_run_text};
    D2Object source = {methods};
    for (unsigned pos = 0; pos <= 2; pos += 2) {
        unsigned n;
        float scale;
        if (D2_FN(fallback, 3, unsigned, D2Object *, unsigned, unsigned, D2Object *, const uint16_t *,
                  unsigned, unsigned, unsigned, unsigned *, D2Object **, float *)
                (fallback, &source, pos, 4 - pos, fonts, L"Inter", 400, 0, 5, &n, &font, &scale) ||
            n != 2 || scale != 1.f || !!font != (pos == 0)) return 0;
        if (font) D2_DROP(font);
    }
    D2_DROP(fallback); D2_DROP(family); D2_DROP(set); D2_DROP(again);
    D2_DROP(fonts); D2_DROP(collection); D2_DROP(f); D2_DROP(f2);
    return 1;
}

static unsigned dw_run_locale(D2Object *source, unsigned pos, unsigned *n, const uint16_t **name) {
    (void)source;
    *n = 4 - pos;
    *name = L"ja-JP";
    return 0;
}
// Factory1 and Factory2: end-user characters, rendering parameters and an
// application-defined font fallback.
static int test_dw_factory2(D2Object *f) {
    static const unsigned params3[] = {0xb7924baa,0x412a391b,0x4ce45c8c,0xdc67d8c2};
    static const unsigned fallback_id[] = {0xefa008f9,0x48bff7a1,0x24f25cb0,0xffc03c71};
    D2Object *eudc, *p, *p3, *builder, *fallback, *system, *font;
    unsigned index = 7;
    int found = 7;
    if (D2_FN(f, 24, unsigned, D2Object **, int)(f, &eudc, 0) || !eudc ||
        D2_FN(eudc, 3, unsigned)(eudc) ||
        D2_FN(eudc, 5, unsigned, const uint16_t *, unsigned *, int *)(eudc, L"Inter", &index, &found) ||
        found || index != ~0u || !D2_FN(eudc, 4, unsigned, unsigned, D2Object **)(eudc, 0, &font) || font)
        return 0;
    D2_DROP(eudc);
    if (D2_FN(f, 29, unsigned, float, float, float, float, unsigned, unsigned, unsigned, D2Object **)
            (f, 1.8f, .5f, .25f, 1.f, 1, 5, 2, &p) || D2_QUERY(p, params3, &p3) || p3 != p ||
        D2_FN(p, 3, float)(p) != 1.8f || D2_FN(p, 4, float)(p) != .5f || D2_FN(p, 8, float)(p) != .25f ||
        D2_FN(p, 7, unsigned)(p) != 5 || D2_FN(p, 9, unsigned)(p) != 2 || D2_FN(p, 10, unsigned)(p) != 5)
        return 0;
    D2_DROP(p3); D2_DROP(p);
    if (D2_FN(f, 25, unsigned, float, float, float, float, unsigned, unsigned, D2Object **)
            (f, 1.8f, .5f, -1.f, 1.f, 1, 5, &p) != 0x80070057 || p) return 0;

    static void *methods[] = {0, 0, 0, dw_run_text, 0, 0, dw_run_locale};
    D2Object source = {methods};
    static const unsigned latin[] = {'a', 'z', 'A', 'Z'}, reversed[] = {'z', 'a'}, all[] = {0, 0x10ffff};
    static const uint16_t *const names[] = {L"No such family", L"Inter"};
#define DW_MAP(b, r, n, locale, base, scale) D2_FN(b, 3, unsigned, const void *, unsigned, const void *, \
        unsigned, D2Object *, const uint16_t *, const uint16_t *, float)(b, r, n, names, 2, NULL, locale, base, scale)
#define DW_RUN(pos, family) D2_FN(fallback, 3, unsigned, D2Object *, unsigned, unsigned, D2Object *, \
        const uint16_t *, unsigned, unsigned, unsigned, unsigned *, D2Object **, float *) \
        (fallback, &source, pos, 4 - pos, NULL, family, 400, 0, 5, &n, &font, &scale)
    unsigned n;
    float scale;
    if (D2_FN(f, 27, unsigned, D2Object **)(f, &builder) ||
        // A range that ends before it starts is accepted and covers nothing.
        DW_MAP(builder, reversed, 1, NULL, NULL, 5.f) ||
        DW_MAP(builder, all, 1, L"de", NULL, 3.f) || DW_MAP(builder, all, 1, NULL, L"Other", 4.f) ||
        DW_MAP(builder, latin, 2, L"ja", NULL, 2.f) ||
        D2_FN(builder, 5, unsigned, D2Object **)(builder, &fallback) ||
        D2_QUERY(fallback, fallback_id, &system) || system != fallback) return 0;
    D2_DROP(system);
    // Only the Japanese rule applies; the base family wins over every rule.
    if (DW_RUN(0, NULL) || !font || scale != 2.f || n != 2) return 0;
    D2_DROP(font);
    if (DW_RUN(0, L"Inter") || !font || scale != 1.f || n != 2) return 0;
    D2_DROP(font);
    if (DW_RUN(2, NULL) || font || scale != 1.f || n != 2) return 0;
    // A fallback keeps its rules when the builder changes or goes away.
    if (D2_FN(f, 26, unsigned, D2Object **)(f, &system) ||
        D2_FN(builder, 4, unsigned, D2Object *)(builder, system) ||
        D2_FN(builder, 4, unsigned, D2Object *)(builder, fallback) || D2_DROP(builder) ||
        DW_RUN(0, NULL) || !font || scale != 2.f) return 0;
    D2_DROP(font); D2_DROP(system);
#undef DW_MAP
#undef DW_RUN
    return !D2_DROP(fallback);
}

static int test_dwrite(void) {
    static const unsigned factory[] = {0xb859ee5a,0x4b5bd838,0xdc1ae8a2,0x48db937d};
    static const unsigned format[] = {0x9c906818,0x4fd331d7,0x5e7c51a1,0x5ab55d22};
    uintptr_t dll = LoadLibraryA("dwrite.dll");
    unsigned (*make)(unsigned, const void *, D2Object **) = GetProcAddress(dll, "DWriteCreateFactory");
    D2Object *f = (void *)1, *other, *copy, *t;
    if (!make || make(0, NULL, &f) != 0x80070057 || f ||
        make(1, format, &f) != 0x80004002 || f || make(2, factory, &f) != 0x80070057 || f ||
        make(0, factory, &f) || !f || make(0, factory, &copy) || f != copy ||
        make(1, factory, &other) || other == f || D2_DROP(other)) return 0;
    D2_DROP(copy);
    if (!test_dw_factory3(f) || !test_dw_factory2(f) || !test_dwrite_services(f)) return 0;
    if (D2_FN(f, 15, unsigned, const void *, void *, unsigned, unsigned, unsigned, float,
              const void *, D2Object **)(f, L"Segoe UI", NULL, 600, 0, 5, 21.f, L"de-DE", &t) ||
        !t || D2_QUERY(t, format, &copy) || copy != t || D2_DROP(copy) != 1) return 0;
    uint16_t name[10];
    unsigned trim[] = {1, 0, 0}, readback[3];
    void *sign = f;
    if (D2_FN(t, 9, unsigned, void *, void *)(t, trim, NULL) ||
        D2_FN(t, 17, unsigned, void *, void **)(t, readback, &sign) || sign || readback[0] != 1 ||
        D2_FN(t, 3, unsigned, unsigned)(t, 2) ||
        D2_FN(t, 11, unsigned)(t) != 2 || D2_FN(t, 22, unsigned)(t) != 600 ||
        D2_FN(t, 25, float)(t) != 21.f || D2_FN(t, 20, unsigned)(t) != 8 ||
        D2_FN(t, 21, unsigned, void *, unsigned)(t, name, 8) != 0x8007007a ||
        D2_FN(t, 21, unsigned, void *, unsigned)(t, name, 9) || name[0] != 'S' || name[8] ||
        D2_FN(t, 27, unsigned, void *, unsigned)(t, name, 6) || name[3] != 'D' || name[5]) return 0;
    D2_DROP(f);
    return D2_DROP(t) == 0;
}

static int test_gdi_outline(uintptr_t dc, uint16_t a) {
    uintptr_t dll = LoadLibraryA("gdi32.dll");
    unsigned (*outline)(uintptr_t,unsigned,unsigned,void *,unsigned,void *,const int *) =
        GetProcAddress(dll, "GetGlyphOutlineW");
    const int matrix[4] = {65536, 0, 0, 65536};
    unsigned m[5], second[5];
    static unsigned char first[4096], next[4096];
    if (!outline || outline(dc,'A',0,m,0,NULL,matrix) == ~0u || !m[0] || !m[1]) return 0;
    // Change only the horizontal scale. A valid glyph and format must not
    // silently produce an untransformed mask for an unsupported MAT2.
    const int stretch_x[4] = {2 * 65536, 0, 0, 65536};
    if (outline(dc,'A',6,second,sizeof next,next,stretch_x) != ~0u) return 0;
    unsigned n = outline(dc,'A',6,m,0,NULL,matrix);
    if (!n || n >= sizeof first || n != ((m[0]+3)&~3u)*m[1]) return 0;
    first[n] = 77;
    if (outline(dc,'A',6,m,n-1,first,matrix) != ~0u ||
        outline(dc,'A',6,m,n,first,matrix) != n || first[n] != 77 ||
        outline(dc,a,0x86,second,n,next,matrix) != n) return 0;
    for (unsigned j = 0; j < 5; ++j) if (m[j] != second[j]) return 0;
    unsigned ink = 0;
    for (unsigned j = 0; j < n; ++j) {
        if (first[j] != next[j] || first[j] > 64) return 0;
        ink += first[j];
    }
    if (!ink || outline(dc,'A',1,m,sizeof next,next,matrix) != ((m[0]+31)/32)*4*m[1] ||
        outline(dc,'A',2,m,0,NULL,matrix) != ~0u) return 0;
    const uint16_t text[] = L"äöüß € „“ – …";
    for (unsigned i = 0; text[i]; ++i) {
        if (text[i] == ' ') continue;
        n = outline(dc,text[i],6,m,sizeof next,next,matrix);
        if (!n || n > sizeof next) return 0;
        ink = 0;
        for (unsigned j = 0; j < n; ++j) ink += next[j];
        if (!ink) return 0;
    }
    return 1;
}

static int test_dwrite_layout(D2Object *target, D2Object *brush, uintptr_t dc,
                              unsigned (*pixel)(uintptr_t, int, int)) {
    static const unsigned factory[] = {0xb859ee5a,0x4b5bd838,0xdc1ae8a2,0x48db937d};
    static const unsigned layout[] = {0x53737037,0x410b6d14,0x180bfe9b,0x6109b72b};
    unsigned (*make)(unsigned, const void *, D2Object **) =
        GetProcAddress(LoadLibraryA("dwrite.dll"), "DWriteCreateFactory");
    D2Object *f, *fmt, *l, *copy;
    if (!make || make(1, factory, &f) ||
        D2_FN(f, 15, unsigned, const void *, void *, unsigned, unsigned, unsigned, float,
              const void *, D2Object **)(f, L"Segoe UI", NULL, 400, 0, 5, 16.f, L"de-DE", &fmt)) return 0;
    D2Object *interop, *face;
    unsigned chars[] = {'A', 'A'};
    uint16_t ids[2];
    if (D2_FN(f,17,unsigned,D2Object **)(f,&interop) ||
        D2_FN(interop,6,unsigned,uintptr_t,D2Object **)(interop,dc,&face) ||
        D2_FN(face,11,unsigned,unsigned *,unsigned,uint16_t *)(face,chars,2,ids) ||
        !ids[0] || ids[0] != ids[1] || !test_gdi_outline(dc, ids[0])) return 0;
    int16_t face_metrics[10];
    int glyph[2][7];
    const float twice[] = {2,0,0,2,6,-5};
    if (D2_FN(face,16,unsigned,float,float,const float *,void *)(face,0,1,NULL,face_metrics) != 0x80070057 ||
        D2_FN(face,16,unsigned,float,float,const float *,void *)(face,16,1,NULL,face_metrics) ||
        face_metrics[0] != 2048 || face_metrics[1] != 1920 || face_metrics[2] != 512 ||
        D2_FN(face,16,unsigned,float,float,const float *,void *)(face,16,1,twice,face_metrics) ||
        face_metrics[1] != 1920 || face_metrics[2] != 512 ||
        D2_FN(face,17,unsigned,float,float,const float *,int,uint16_t *,unsigned,void *,int)
            (face,16,1,NULL,0,ids,2,glyph,0) ||
        glyph[0][1] <= 0 || glyph[0][1] % 128 || glyph[0][1] != glyph[1][1]) return 0;
    D2_DROP(interop);
    static const unsigned params_id[] = {0x2f0da53a,0x47cd2add,0xecd9ee82,0x758e6834};
    D2Object *params, *same;
    if (D2_FN(f,10,unsigned,D2Object **)(f,&params) || !params ||
        D2_QUERY(params,params_id,&same) || same != params || D2_DROP(same) != 1 ||
        D2_FN(params,3,float)(params) <= 0.f || D2_DROP(params)) return 0;
    unsigned (*custom)(D2Object *,float,float,float,unsigned,unsigned,D2Object **) =
        D2_FN(f,12,unsigned,float,float,float,unsigned,unsigned,D2Object **);
    if (custom(f,0,0,0,0,0,&params) != 0x80070057 || params ||
        custom(f,1.5f,.5f,.25f,1,1,&params) ||
        D2_FN(params,3,float)(params) != 1.5f || D2_FN(params,4,float)(params) != .5f ||
        D2_FN(params,5,float)(params) != .25f || D2_FN(params,6,unsigned)(params) != 1 ||
        D2_FN(params,7,unsigned)(params) != 1) return 0;
    D2_FN(target,36,void,D2Object *)(target,params);
    if (D2_DROP(params) != 1) return 0;
    D2_FN(target,37,void,D2Object **)(target,&same);
    if (same != params) return 0;
    D2_FN(target,36,void,D2Object *)(target,NULL);
    if (D2_DROP(same)) return 0;
    D2_FN(target,37,void,D2Object **)(target,&same);
    if (same) return 0;
    // A measurement-only layout with a large pixels-per-DIP value must
    // retain the font's logical line height even with a capped raster size.
    D2Object *scaled;
    struct { unsigned length, spaces, newline; float height, baseline; int trimmed; } line, details[3];
    unsigned count;
    if (D2_FN(f, 19, unsigned, const void *, unsigned, D2Object *, float, float, float, void *, int, D2Object **)
            (f, L"", 0, fmt, 0.f, 0.f, 96.f, NULL, 0, &scaled) ||
        D2_FN(scaled, 59, unsigned, void *, unsigned, unsigned *)(scaled, &line, 1, &count) ||
        count != 1 || line.height < 14.f || line.height > 32.f ||
        line.baseline <= 0 || line.baseline >= line.height || D2_DROP(scaled)) return 0;
    D2Object *hard;
    const uint16_t hard_text[] = {0xd83d, 0xde00, ' ', '\r', '\n', 'A', '\n', 'B'};
    if (D2_FN(f, 18, unsigned, const void *, unsigned, D2Object *, float, float, D2Object **)
            (f, hard_text, 8, fmt, 200.f, 100.f, &hard)) return 0;
    struct { float width; uint16_t length, flags; } clusters[6];
    if (D2_FN(hard,62,unsigned,void *,unsigned,unsigned *)(hard,NULL,0,&count) != 0x8007007a ||
        count != 6 || D2_FN(hard,62,unsigned,void *,unsigned,unsigned *)(hard,clusters,6,&count) ||
        clusters[0].length != 2 || clusters[1].flags != 3 || clusters[2].length != 2 ||
        !(clusters[2].flags & 4) || clusters[2].width || !(clusters[3].width > 0)) return 0;
    D2Object *ellipsis, *returned;
    unsigned trim_opts[] = {1,0,0}, saved[3], conditions[2];
    struct { float width, height, baseline; int sideways; } em;
    if (D2_FN(f,20,unsigned,D2Object *,D2Object **)(f,fmt,&ellipsis) || !ellipsis ||
        D2_FN(ellipsis,4,unsigned,void *)(ellipsis,&em) || !(em.width > 0) ||
        !(em.height > em.baseline && em.baseline > 0) ||
        D2_FN(ellipsis,6,unsigned,unsigned *,unsigned *)(ellipsis,conditions,conditions+1) ||
        conditions[0] != 0 || conditions[1] != 0 ||
        D2_FN(hard,9,unsigned,void *,D2Object *)(hard,trim_opts,ellipsis) || D2_DROP(ellipsis) != 1 ||
        D2_FN(hard,17,unsigned,void *,D2Object **)(hard,saved,&returned) ||
        returned != ellipsis || saved[0] != 1 || D2_DROP(returned) != 1 ||
        D2_FN(hard,9,unsigned,void *,D2Object *)(hard,trim_opts,NULL)) return 0;
    // A replacement character must use the supplied object's measured
    // advance and draw callback, never the missing glyph of the font.
    D2Object *embedded;
    typedef struct { unsigned first, length; } Span;
    Span region = {0, 1}, actual;
    if (D2_FN(f,18,unsigned,const void *,unsigned,D2Object *,float,float,D2Object **)
            (f,L"\ufffc",1,fmt,64.f,40.f,&embedded) ||
        D2_FN(f,20,unsigned,D2Object *,D2Object **)(f,fmt,&ellipsis) ||
        D2_FN(embedded,39,unsigned,D2Object *,Span)(embedded,ellipsis,region) ||
        D2_DROP(ellipsis) != 1 ||
        D2_FN(embedded,54,unsigned,unsigned,D2Object **,Span *)(embedded,0,&returned,&actual) ||
        returned != ellipsis || actual.first || actual.length != 1 || D2_DROP(returned) != 1 ||
        D2_FN(embedded,62,unsigned,void *,unsigned,unsigned *)(embedded,clusters,6,&count) ||
        count != 1 || clusters[0].length != 1 || clusters[0].width != em.width) return 0;
    D2Object *split;
    Span tail = {3, 1};
    float inline_width;
    if (D2_FN(embedded,63,unsigned,float *)(embedded,&inline_width) || inline_width != em.width ||
        D2_FN(f,18,unsigned,const void *,unsigned,D2Object *,float,float,D2Object **)
            (f,L"A\r\n\ufffc",4,fmt,64.f,64.f,&split) ||
        D2_FN(split,39,unsigned,D2Object *,Span)(split,ellipsis,tail) ||
        D2_FN(split,59,unsigned,void *,unsigned,unsigned *)(split,details,3,&count) ||
        count != 2 || details[0].length != 3 || details[0].newline != 2 ||
        details[1].length != 1 || details[1].newline || details[1].height < em.height ||
        D2_FN(split,54,unsigned,unsigned,D2Object **,Span *)(split,0,&returned,&actual) ||
        returned || actual.first || actual.length != 3 || D2_DROP(split)) return 0;
    // A hard break can precede text on the inline object's final line.
    tail.first = 5;
    if (D2_FN(f,18,unsigned,const void *,unsigned,D2Object *,float,float,D2Object **)
            (f,L"A\nB\rC\ufffc",6,fmt,64.f,80.f,&split) ||
        D2_FN(split,39,unsigned,D2Object *,Span)(split,ellipsis,tail) ||
        D2_FN(split,59,unsigned,void *,unsigned,unsigned *)(split,details,3,&count) ||
        count != 3 || details[0].length != 2 || details[0].newline != 1 ||
        details[1].length != 2 || details[1].newline != 1 || details[2].length != 2 ||
        details[2].newline || details[2].height < em.height || D2_DROP(split)) return 0;
    D2Object *short_line;
    if (D2_FN(f,18,unsigned,const void *,unsigned,D2Object *,float,float,D2Object **)
            (f,L"Unicode \u20ac label",15,fmt,50.f,50.f,&short_line) ||
        D2_FN(short_line,5,unsigned,unsigned)(short_line,1) ||
        D2_FN(f,20,unsigned,D2Object *,D2Object **)(f,fmt,&ellipsis) ||
        D2_FN(short_line,9,unsigned,void *,D2Object *)(short_line,trim_opts,ellipsis) || D2_DROP(ellipsis) != 1 ||
        D2_FN(short_line,59,unsigned,void *,unsigned,unsigned *)(short_line,&line,1,&count) ||
        count != 1 || !line.trimmed || line.length != 15 ||
        D2_FN(short_line,28,unsigned,float)(short_line,500.f) ||
        D2_FN(short_line,59,unsigned,void *,unsigned,unsigned *)(short_line,&line,1,&count) ||
        line.trimmed || D2_DROP(short_line)) return 0;
    uint16_t text[] = {'T','e','s','t',' ','M','a','i','l'};
    if (D2_FN(f, 19, unsigned, void *, unsigned, D2Object *, float, float, float, void *, int, D2Object **)
            (f, text, 9, fmt, 200.f, 100.f, 1.f, NULL, 0, &l) ||
        D2_QUERY(l, layout, &copy) || l != copy || D2_DROP(copy) != 1 || D2_DROP(fmt) || D2_DROP(f)) return 0;
    text[0] = 0;
    float width;
    struct { float left, top, width, trailing, height, maxw, maxh; unsigned depth, lines; } m;
    if (D2_FN(l, 63, unsigned, float *)(l, &width) || width <= 0 ||
        D2_FN(l, 60, unsigned, void *)(l, &m) || m.width <= width || m.height <= 0 || m.lines != 1 ||
        D2_FN(l, 59, unsigned, void *, unsigned, unsigned *)(l, NULL, 0, &count) != 0x8007007a || count != 1 ||
        D2_FN(l, 59, unsigned, void *, unsigned, unsigned *)(l, &line, 1, &count) || line.length != 9 ||
        D2_FN(l, 28, unsigned, float)(l, width) || D2_FN(l, 60, unsigned, void *)(l, &m) || m.lines != 2) return 0;
    if (D2_FN(l, 59, unsigned, void *, unsigned, unsigned *)(l, details, 1, &count) != 0x8007007a ||
        count != 2 || D2_FN(l, 59, unsigned, void *, unsigned, unsigned *)(l, details, 2, &count) ||
        count != 2 || details[0].length != 5 || details[0].spaces != 1 || details[0].newline ||
        details[1].length != 4 || details[1].spaces || details[1].newline ||
        details[0].height + details[1].height != m.height ||
        D2_FN(hard, 59, unsigned, void *, unsigned, unsigned *)(hard, details, 3, &count) ||
        count != 3 || details[0].length != 5 || details[0].spaces != 3 || details[0].newline != 2 ||
        details[1].length != 2 || details[1].spaces != 1 || details[1].newline != 1 ||
        details[2].length != 1 || details[2].spaces || details[2].newline || D2_DROP(hard)) return 0;
    if (D2_FN(l, 10, unsigned, unsigned, float, float)(l, 2, 1.f, 1.f) != 0x80070057 ||
        D2_FN(l, 10, unsigned, unsigned, float, float)(l, 1, 48.f, 16.f) ||
        D2_FN(l, 60, unsigned, void *)(l, &m) || m.height != 96.f || m.lines != 2 ||
        D2_FN(l, 59, unsigned, void *, unsigned, unsigned *)(l, details, 2, &count) ||
        details[0].height != 48.f || details[1].baseline != 16.f) return 0;
    typedef struct { float x, y; } Origin;
    float blue[] = {0, 0, 1, 1}, area[] = {112, 8, 205, 48};
    D2_BEGIN(target);
    D2_FN(target, 47, void, float *)(target, blue);
    D2_FN(target, 28, void, Origin, D2Object *, D2Object *, unsigned)
        (target, (Origin){208, 80}, embedded, brush, 0);
    D2_FN(target, 28, void, Origin, D2Object *, D2Object *, unsigned)
        (target, (Origin){8, 8}, l, brush, 2);
    D2_FN(target, 27, void, const void *, unsigned, D2Object *, void *, D2Object *, unsigned, unsigned)
        (target, L"Text", 4, l, area, brush, 0, 0);
    float advances[] = {40, 16};
    Origin offsets[] = {{0, 0}, {8, 24}};
    struct {
        D2Object *face;
        float size;
        unsigned count;
        uint16_t *ids;
        float *advances;
        Origin *offsets;
        unsigned sideways, level;
    } run = {face, 16, 2, ids, advances, offsets, 0, 0};
    D2_FN(target, 29, void, Origin, void *, D2Object *, unsigned)
        (target, (Origin){112, 128}, &run, brush, 0);
    if (D2_END(target, NULL, NULL)) return 0;
    unsigned dots = 0;
    for (int y = 80; y < 112; ++y)
        for (int x = 208; x < 240; ++x)
            dots += pixel(dc, x, y) != 0xff0000;
    if (!dots || dots > 64 ||
        D2_FN(embedded,39,unsigned,D2Object *,Span)(embedded,NULL,region) ||
        D2_FN(embedded,54,unsigned,unsigned,D2Object **,Span *)(embedded,0,&returned,NULL) ||
        returned || D2_DROP(embedded)) return 0;
    // Both glyphs are identical after accounting for the explicit advance
    // and offset. The intermediate area must retain the clear color.
    unsigned ink = 0;
    for (int y = 110; y < 130; ++y)
        for (int x = 112; x < 128; ++x) {
            unsigned p = pixel(dc, x, y);
            if (p != pixel(dc, x + 48, y - 24) || pixel(dc, x + 24, y) != 0xff0000) return 0;
            ink += p != 0xff0000;
        }
    if (ink < 10) return 0;
    ids[0] = 0xffff;
    D2_BEGIN(target);
    D2_FN(target, 29, void, Origin, void *, D2Object *, unsigned)
        (target, (Origin){0, 0}, &run, brush, 0);
    if (D2_END(target, NULL, NULL) != 0x80070057) return 0;
    D2_DROP(face);
    unsigned left = 0, right = 0;
    for (int y = 8; y < 48; y += 2)
        for (int x = 8; x < 48; x += 2) {
            left += pixel(dc, x, y) != 0xff0000;
            right += pixel(dc, x + 104, y) != 0xff0000;
        }
    unsigned second = 0;
    for (int y = 38; y < 82; y += 2)
        for (int x = 8; x < 48; x += 2) {
            if (pixel(dc, x, y) == 0xff0000) continue;
            if (y < 54) return 0;
            ++second;
        }
    return D2_DROP(l) == 0 && left > 5 && right > 5 && second > 5 && pixel(dc, 0, 0) == 0xff0000;
}
