// SPDX-License-Identifier: MIT
// IWICBitmapEncoder for PNG files with one frame. The frame collects its rows
// with eight bits per channel, the file is written when the encoder commits.
#include "wic_encode.h"

typedef struct Frame Frame;
typedef struct {
    Object base;
    Object *stream;
    Frame *frame;           // counted, so that Commit can write it
    unsigned committed;
} Encoder;
struct Frame {
    Object base;
    uint32_t *pixels;       // straight BGRA
    unsigned width, height, rows, open, committed;
    double dpi_x, dpi_y;
};
typedef struct { Object base; unsigned filter; } Options;
typedef struct { // PROPBAG2
    unsigned type;
    uint16_t vt, clipboard;
    unsigned hint;
    uint16_t *name;
    Guid clsid;
} Property;
typedef struct { // VARIANT
    uint16_t vt, reserved[3];
    union { uint8_t byte; int16_t truth; uintptr_t pad[2]; uint64_t wide; } value;
} Variant;
_Static_assert(sizeof(Property) == (sizeof(void *) == 4 ? 32 : 40), "PROPBAG2 ABI");
_Static_assert(sizeof(Variant) == (sizeof(void *) == 4 ? 16 : 24), "VARIANT ABI");
static const void *const encoder_methods[13], *const encode_methods[14], *const option_methods[8];

const Guid wxe_png_encoder = {0x27949969,0x876a,0x41d7,{0x94,0x47,0x56,0x8f,0x6a,0x35,0xa4,0xdc}};
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const Guid png = {0x1b7cfaf4,0x713f,0x473c,{0xbb,0xcd,0x61,0x37,0x42,0x5f,0xae,0xaf}};
static const Guid bgra = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
enum { VT_BOOLEAN = 11, VT_BYTE = 17, FILTERS = 7, SIDE = 16384 };
static const char *const option_names[] = {"InterlaceOption", "FilterOption"};
enum { OPTIONS = 2 };

int NATIVE wxe_save_png_at(void *, const uint32_t *, int, int, int, int, double, double);
void *__stdcall CoTaskMemAlloc(size_t);
Hr __stdcall WICConvertBitmapSource(const Guid *, Object *, Object **);

static unsigned hold(Object *o) { return ((unsigned (*)(Object *))o->v[1])(o); }
static unsigned drop(Object *o) { return ((unsigned (*)(Object *))o->v[2])(o); }
static unsigned retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static unsigned release(Object *o) {
    unsigned n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    if (o->v == encoder_methods) {
        Encoder *e = (Encoder *)o;
        if (e->stream) drop(e->stream);
        if (e->frame) drop(&e->frame->base);
    } else if (o->v == encode_methods && ((Frame *)o)->pixels) {
        HeapFree(GetProcessHeap(), 0, ((Frame *)o)->pixels);
    }
    HeapFree(GetProcessHeap(), 0, o);
    return 0;
}
static Hr query(Object *o, const Guid *id, void **out) {
    static const Guid bag = {0x22f55882,0x280b,0x11d0,{0xa8,0xa9,0x00,0xa0,0xc9,0x0c,0x20,0x04}};
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    if (!same(id, &unknown) && !(o->v == encoder_methods && wic_id(id, 0x103)) &&
        !(o->v == encode_methods && wic_id(id, 0x105)) && !(o->v == option_methods && same(id, &bag)))
        return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}

// The options of a frame, IPropertyBag2.
static int option_find(const Property *p) {
    if (p->name)
        for (int i = 0; i < OPTIONS; ++i) {
            unsigned n = 0;
            while (option_names[i][n] && p->name[n] == (uint8_t)option_names[i][n]) ++n;
            if (!option_names[i][n] && !p->name[n]) return i;
        }
    return -1;
}
static Hr option_read(Options *o, unsigned count, const Property *p, void *log, Variant *out, Hr *status) {
    (void)log;
    if (!p || !out || !status) return POINTER;
    Hr hr = 0;
    for (unsigned i = 0; i < count; ++i) {
        int k = option_find(p + i);
        out[i] = (Variant){0};
        status[i] = k < 0 ? 0x80070490u : 0; // ERROR_NOT_FOUND
        if (k < 0) { hr = 0x80004005u; continue; }
        out[i].vt = k ? VT_BYTE : VT_BOOLEAN;
        if (k) out[i].value.byte = (uint8_t)o->filter;
    }
    return hr;
}
static Hr option_write(Options *o, unsigned count, const Property *p, const Variant *in) {
    if (!p || !in) return POINTER;
    for (unsigned i = 0; i < count; ++i) {
        int k = option_find(p + i);
        if (k < 0) return 0x80070490u;
        if (in[i].vt != (k ? VT_BYTE : VT_BOOLEAN)) return 0x88982f8eu; // PROPERTYUNEXPECTEDTYPE
        if (k) {
            // Which filter compresses a row does not change the image.
            if (in[i].value.byte >= FILTERS) return INVALID;
            o->filter = in[i].value.byte;
        } else if (in[i].value.truth) {
            return NO_OPERATION; // interlaced files are not written
        }
    }
    return 0;
}
static Hr option_count(Options *o, unsigned *out) {
    (void)o;
    if (!out) return POINTER;
    *out = OPTIONS;
    return 0;
}
static Hr option_info(Options *o, unsigned first, unsigned count, Property *out, unsigned *actual) {
    (void)o;
    if (!out || !actual) return POINTER;
    *actual = 0;
    if (first >= OPTIONS) return INVALID;
    for (unsigned i = first; i < OPTIONS && *actual < count; ++i) {
        unsigned n = 0;
        while (option_names[i][n]) ++n;
        uint16_t *name = CoTaskMemAlloc((n + 1) * sizeof *name);
        if (!name) return MEMORY;
        for (unsigned k = 0; k <= n; ++k) name[k] = (uint8_t)option_names[i][k];
        out[(*actual)++] = (Property){.type = 1, .vt = i ? VT_BYTE : VT_BOOLEAN, .name = name};
    }
    return 0;
}
static Hr option_load(Options *o, const uint16_t *name, unsigned hint, void *object, void *log) {
    (void)o; (void)name; (void)hint; (void)object; (void)log;
    return NO_OPERATION;
}
static const void *const option_methods[] = {
    query, retain, release, option_read, option_write, option_count, option_info, option_load
};

// The frame, IWICBitmapFrameEncode.
static Hr frame_open(Frame *f, Object *options) {
    (void)options; // no option changes the image
    if (f->open) return WRONG_STATE;
    f->open = 1;
    return 0;
}
static Hr frame_size(Frame *f, unsigned w, unsigned h) {
    if (!f->open) return NOT_READY;
    if (f->rows || f->committed) return WRONG_STATE;
    if (!w || !h || w > SIDE || h > SIDE) return INVALID;
    f->width = w;
    f->height = h;
    return 0;
}
static Hr frame_dpi(Frame *f, double x, double y) {
    if (!f->open) return NOT_READY;
    if (f->committed) return WRONG_STATE;
    if (!(x >= 0 && y >= 0 && x < 1e6 && y < 1e6)) return INVALID;
    f->dpi_x = x;
    f->dpi_y = y;
    return 0;
}
// The caller gets the closest format, which is always the same one here.
static Hr frame_format(Frame *f, Guid *id) {
    if (!id) return POINTER;
    if (!f->open) return NOT_READY;
    if (f->rows || f->committed) return WRONG_STATE;
    *id = bgra;
    return 0;
}
static Hr frame_reserve(Frame *f, unsigned rows) {
    if (!f->open) return NOT_READY;
    if (f->committed || !f->width) return WRONG_STATE;
    if (!rows || rows > f->height - f->rows) return 0x88982f8bu; // UNEXPECTEDSIZE
    if (f->pixels) return 0;
    if (f->height > MAX_BYTES / 4 / f->width) return MEMORY;
    f->pixels = HeapAlloc(GetProcessHeap(), 0, (size_t)f->width * f->height * 4);
    return f->pixels ? 0 : MEMORY;
}
static Hr frame_pixels(Frame *f, unsigned rows, unsigned stride, unsigned bytes, const uint8_t *from) {
    if (!from) return INVALID;
    Hr hr = frame_reserve(f, rows);
    if (hr) return hr;
    unsigned row = f->width * 4;
    if (stride < row) return INVALID;
    if ((uint64_t)stride * (rows - 1) + row > bytes) return SMALL;
    uint8_t *to = (uint8_t *)(f->pixels + (size_t)f->rows * f->width);
    for (unsigned y = 0; y < rows; ++y, to += row, from += stride)
        for (unsigned x = 0; x < row; ++x) to[x] = from[x];
    f->rows += rows;
    return 0;
}
static Hr frame_source(Frame *f, Object *source, const Rect *rect) {
    if (!source) return INVALID;
    if (!f->open) return NOT_READY;
    Rect r = {0};
    Hr hr = CALL(source, 3, int *, int *)(source, &r.w, &r.h);
    if (hr) return hr;
    // An empty area at the origin also stands for the whole image, WPF passes it.
    if (rect && (rect->x || rect->y || rect->w || rect->h)) r = *rect;
    if (r.w < 1 || r.h < 1) return INVALID;
    if (!f->width) hr = frame_size(f, (unsigned)r.w, (unsigned)r.h);
    if (!hr && (unsigned)r.w != f->width) hr = INVALID;
    if (!hr) hr = frame_reserve(f, (unsigned)r.h);
    if (hr) return hr;
    Object *image;
    hr = WICConvertBitmapSource(&bgra, source, &image);
    if (hr) return hr;
    unsigned row = f->width * 4;
    hr = CALL(image, 7, const Rect *, unsigned, unsigned, void *)(
        image, &r, row, row * (unsigned)r.h, f->pixels + (size_t)f->rows * f->width);
    drop(image);
    if (!hr) f->rows += (unsigned)r.h;
    return hr;
}
static Hr frame_commit(Frame *f) {
    if (!f->open) return NOT_READY;
    if (f->committed || !f->width || f->rows != f->height) return WRONG_STATE;
    f->committed = 1;
    return 0;
}

// The parts that a file written here does not have.
static Hr no_object(Object *o, void *value) { (void)o; (void)value; return NO_OPERATION; }
static Hr no_contexts(Object *o, unsigned count, void **contexts) {
    (void)o; (void)contexts;
    return count ? NO_OPERATION : 0;
}

// The file, IWICBitmapEncoder.
static Hr encoder_open(Encoder *e, Object *stream, unsigned cache) {
    if (!stream || cache > 2) return INVALID;
    if (e->stream) return WRONG_STATE;
    hold(stream);
    e->stream = stream;
    return 0;
}
static Hr encoder_container(Encoder *e, Guid *out) {
    (void)e;
    if (!out) return POINTER;
    *out = png;
    return 0;
}
static Hr encoder_info(Encoder *e, void **out) { (void)e; return wxe_wic_encoder_info(out); }
static Hr encoder_frame(Encoder *e, Frame **out, Options **options) {
    if (options) *options = NULL;
    if (!out) return POINTER;
    *out = NULL;
    if (!e->stream) return NOT_READY;
    if (e->committed) return WRONG_STATE;
    if (e->frame) return NO_OPERATION; // a PNG file has one image
    if (options && !(*options = create(option_methods, sizeof **options))) return MEMORY;
    Frame *f = create(encode_methods, sizeof *f);
    if (!f) {
        if (options) { release(&(*options)->base); *options = NULL; }
        return MEMORY;
    }
    retain(&f->base);
    e->frame = f;
    *out = f;
    return 0;
}
static Hr encoder_commit(Encoder *e) {
    if (!e->stream) return NOT_READY;
    if (e->committed) return WRONG_STATE;
    Frame *f = e->frame;
    if (!f) return 0x88982f62u; // FRAMEMISSING
    if (!f->committed) return WRONG_STATE;
    int status = wxe_save_png_at(e->stream, f->pixels, (int)f->width, (int)f->height, (int)f->width, 0,
                                 f->dpi_x, f->dpi_y);
    if (status) return status == 3 ? MEMORY : 0x88982f70u; // STREAMWRITE
    e->committed = 1;
    return 0;
}
static const void *const encode_methods[] = {
    query, retain, release, frame_open, frame_size, frame_dpi, frame_format, no_contexts, no_object, no_object,
    frame_pixels, frame_source, frame_commit, no_object
};
static const void *const encoder_methods[] = {
    query, retain, release, encoder_open, encoder_container, encoder_info, no_contexts, no_object, no_object,
    no_object, encoder_frame, encoder_commit, no_object
};
Hr wxe_wic_encoder(Object *factory, const Guid *container, const Guid *vendor, void **out) {
    static const Guid microsoft = {0xf0e749ca,0xedef,0x4589,{0xa7,0x3a,0xee,0x0e,0x62,0x6a,0x2a,0x2b}};
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (!container) return INVALID;
    if (!same(container, &png) || (vendor && !same(vendor, &microsoft))) return NO_COMPONENT;
    *out = create(encoder_methods, sizeof(Encoder));
    return *out ? 0 : MEMORY;
}

// Agrees with a frame on the pixel format. The caller writes the returned
// image, which is the given one if the encoder takes its format.
WIC_EXPORT(WICSetEncoderFormat_Proxy, 16)
Hr WICSetEncoderFormat_Proxy(Object *source, Object *colors, Object *frame, Object **out) {
    (void)colors; // only for formats with a palette
    if (!out) return POINTER;
    *out = NULL;
    if (!source || !frame) return INVALID;
    Guid id;
    Hr hr = CALL(source, 4, Guid *)(source, &id);
    if (!hr) hr = CALL(frame, 6, Guid *)(frame, &id);
    return hr ? hr : WICConvertBitmapSource(&id, source, out);
}
