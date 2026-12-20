// SPDX-License-Identifier: MIT
// IWICStream over a fixed caller-owned buffer. Clones have their own cursor
// and share the external buffer, whose lifetime is controlled by the caller.
typedef struct {
    Object base;
    uint8_t *bytes;
    unsigned length;
    uint64_t position;
} WicStream;
typedef struct {
    void *name;
    unsigned type;
    uint64_t size;
    unsigned times[6], mode, locks, clsid[4], state, reserved;
} WicStat;
static const void *const stream_methods[18];
enum {
    STREAM_UNINITIALIZED = 0x88982f0c, STREAM_WRONG_STATE = 0x88982f04,
    STREAM_BAD_SEEK = 0x80030001, STREAM_FULL = 0x80030070
};
static Hr stream_query(Object *o, const Guid *id, void **out) {
    static const Guid wic = {0x135ff860,0x22b7,0x4ddf,{0xb0,0xf6,0x21,0x8f,0x4f,0x29,0x9a,0x43}};
    static const Guid stream = {12,0,0,{0xc0,0,0,0,0,0,0,0x46}};
    static const Guid seq = {0x0c733a30,0x2a1c,0x11ce,{0xad,0xe5,0,0xaa,0,0x44,0x77,0x3d}};
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    if (!same(id,&unknown) && !same(id,&wic) && !same(id,&stream) && !same(id,&seq))
        return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static Hr stream_create(Object *factory, WicStream **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = create(stream_methods,sizeof(WicStream));
    GFX_COUNT(GS_WIC_STREAM);
    return *out ? 0 : MEMORY;
}
static Hr stream_init(WicStream *s, uint8_t *bytes, unsigned length) {
    if (!bytes) return INVALID;
    if (s->bytes) return STREAM_WRONG_STATE;
    s->bytes = bytes;
    s->length = length;
    return 0;
}
static Hr stream_seek(WicStream *s, int64_t delta, unsigned origin, uint64_t *at) {
    if (!s->bytes) return STREAM_UNINITIALIZED;
    if (origin > 2) return STREAM_BAD_SEEK;
    uint64_t base = origin == 2 ? s->length : origin == 1 ? s->position : 0;
    uint64_t pos = base + (uint64_t)delta;
    if ((delta < 0 && pos > base) || pos > INT64_MAX) return STREAM_BAD_SEEK;
    s->position = pos;
    if (at) *at = pos;
    return 0;
}
static Hr stream_transfer(WicStream *s, void *data, unsigned n, unsigned *done, int write) {
    if (done) *done = 0;
    if (!s->bytes) return STREAM_UNINITIALIZED;
    if (n && !data) return POINTER;
    unsigned available = s->position < s->length ? s->length - (unsigned)s->position : 0;
    unsigned len = n < available ? n : available;
    if (len) {
        uint8_t *p = s->bytes + s->position;
        uint8_t *dst = write ? p : data;
        const uint8_t *src = write ? data : p;
        if ((uintptr_t)dst - (uintptr_t)src < len) {
            for (unsigned i = len; i; --i) dst[i-1] = src[i-1];
        } else {
            for (unsigned i = 0; i < len; ++i) dst[i] = src[i];
        }
        s->position += len;
    }
    if (done) *done = len;
    return n == len ? 0 : write ? STREAM_FULL : 1;
}
static Hr stream_read(WicStream *s, void *data, unsigned n, unsigned *done) {
    return stream_transfer(s,data,n,done,0);
}
static Hr stream_write(WicStream *s, const void *data, unsigned n, unsigned *done) {
    return stream_transfer(s,(void *)data,n,done,1);
}
static Hr stream_resize(WicStream *s, uint64_t size) {
    if (!s->bytes) return STREAM_UNINITIALIZED;
    return size == s->length ? 0 : STREAM_BAD_SEEK;
}
static Hr stream_commit(WicStream *s, unsigned flags) {
    (void)flags;
    return s->bytes ? 0 : STREAM_UNINITIALIZED;
}
static Hr stream_stat(WicStream *s, WicStat *stat, unsigned flags) {
    if (!stat) return POINTER;
    if (!s->bytes) return STREAM_UNINITIALIZED;
    if (flags > 1) return INVALID;
    *stat = (WicStat){.type=2,.size=s->length,.mode=2};
    return 0;
}
static Hr stream_clone(WicStream *s, WicStream **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!s->bytes) return STREAM_UNINITIALIZED;
    WicStream *copy = create(stream_methods,sizeof *copy);
    if (!copy) return MEMORY;
    copy->bytes = s->bytes;
    copy->length = s->length;
    copy->position = s->position;
    *out = copy;
    return 0;
}
static const void *const stream_methods[] = {
    stream_query, retain, release, stream_read, stream_write, stream_seek,
    stream_resize, unsupported, stream_commit, unsupported, unsupported,
    unsupported, stream_stat, stream_clone, unsupported, unsupported, stream_init, unsupported
};
