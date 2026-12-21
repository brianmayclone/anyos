// SPDX-License-Identifier: MIT
// Immutable local monikers. Parsing does not instantiate a server. Class
// binding uses the process-private registry, never network activation.
#pragma once
#ifdef _M_IX86
uint32_t API GetFileAttributesW(const uint16_t *);
#else
__declspec(dllimport) uint32_t GetFileAttributesW(const uint16_t *);
#endif

typedef struct {
    const void *const *vt;
    uint32_t refs, kind, len, prefix;
    Guid target;
    uint16_t name[];
} LocalMoniker;
enum { MK_FILE = 2, MK_ITEM = 4, MK_URL = 6, MK_CLASS = 7, MK_SYNTAX = 0x800401e4u };
static const void *const mk_methods[23];

static uint32_t API mk_add(LocalMoniker *o) {
    return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API mk_release(LocalMoniker *o) {
    uint32_t n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) free(o);
    return n;
}
static uint32_t API mk_query(LocalMoniker *o, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    Guid g = {{0,0,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    g.bytes[0] = iid->bytes[0];
    g.bytes[1] = iid->bytes[1];
    unsigned v = g.bytes[0] + 256 * g.bytes[1];
    if (!equal_id(&g, iid) || (v != 0 && v != 15 && v != 0x109 && v != 0x10c))
        return 0x80004002u;
    *out = o;
    mk_add(o);
    return 0;
}
static uint32_t API mk_class(LocalMoniker *o, Guid *id) {
    static const Guid file = {{3,3,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    static const Guid item = {{4,3,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    static const Guid cls = {{0x1a,3,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    if (!id) return BAD_PTR;
    static const Guid url = {{0xe0,0xc9,0xea,0x79,0xf9,0xba,0xce,0x11,0x8c,0x82,0,0xaa,0,0x4b,0xa9,0x0b}};
    *id = o->kind == MK_FILE ? file : o->kind == MK_ITEM ? item : o->kind == MK_URL ? url : cls;
    return 0;
}
static uint32_t API mk_dirty(LocalMoniker *o) { (void)o; return 1; }
static uint32_t API mk_bind(LocalMoniker *o, void *ctx, void *left, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!ctx || !iid) return INVALID_ARG;
    if (left || o->kind != MK_CLASS) return NOT_IMPL;
    return CoGetClassObject(&o->target, INPROC_SERVER, NULL, iid, out);
}
static uint16_t mk_fold(uint16_t c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static uint16_t mk_unit(LocalMoniker *o, unsigned i) {
    return o->kind == MK_URL ? o->name[i] : mk_fold(o->name[i]);
}
static uint32_t API mk_equal(LocalMoniker *o, LocalMoniker *other) {
    if (!other || other->vt != mk_methods) return 1;
    if (o->kind != other->kind || o->len - o->prefix != other->len - other->prefix) return 1;
    for (unsigned i = 0; i < o->len - o->prefix; ++i)
        if (mk_unit(o,o->prefix + i) != mk_unit(other,other->prefix + i)) return 1;
    return 0;
}
static uint32_t API mk_hash(LocalMoniker *o, uint32_t *hash) {
    if (!hash) return BAD_PTR;
    uint32_t v = 0;
    for (unsigned i = o->prefix; i < o->len; ++i) v = 37 * v + mk_unit(o,i);
    *hash = v;
    return 0;
}
static uint32_t API mk_display(LocalMoniker *o, void *ctx, void *left, uint16_t **out) {
    (void)ctx;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (left) return NOT_IMPL;
    *out = CoTaskMemAlloc((o->len + 1) * sizeof(uint16_t));
    if (!*out) return 0x8007000eu;
    for (unsigned i = 0; i <= o->len; ++i) (*out)[i] = o->name[i];
    return 0;
}
static uint32_t API mk_kind(LocalMoniker *o, uint32_t *kind) {
    if (!kind) return BAD_PTR;
    *kind = o->kind;
    return 0;
}
// Unavailable methods must still pop the right argument count on x86.
static uint32_t API mk2(void *o, void *a) { (void)o;(void)a;return NOT_IMPL; }
static uint32_t API mk3(void *o, void *a, uintptr_t b) { (void)b;return mk2(o,a); }
static uint32_t API mk4(void *o, void *a, uintptr_t b, void *c) { (void)c;return mk3(o,a,b); }
static uint32_t API mk5(void *o, void *a, uintptr_t b, void *c, void *d) { (void)d;return mk4(o,a,b,c); }
static uint32_t API mk6(void *o, void *a, uintptr_t b, void *c, void *d, void *e) {
    (void)e;
    return mk5(o,a,b,c,d);
}
static const void *const mk_methods[23] = {
    mk_query, mk_add, mk_release, mk_class, mk_dirty, mk2, mk3, mk2,
    mk_bind, mk5, mk5, mk4, mk3, mk_equal, mk_hash, mk4, mk4, mk2,
    mk3, mk3, mk_display, mk6, mk_kind
};
static uint32_t mk_parts(const uint16_t *prefix, const uint16_t *name, const Guid *id, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name || (!prefix && !*name)) return INVALID_ARG;
    unsigned split = 0;
    while (prefix && split < 32768 && prefix[split]) ++split;
    unsigned n = split;
    while (n < 32768 && name[n - split]) ++n;
    if (n == 32768) return MK_SYNTAX;
    LocalMoniker *o = malloc(sizeof(*o) + (n + 1) * sizeof(*name));
    if (!o) return 0x8007000eu;
    o->vt = mk_methods;
    o->refs = 1;
    o->kind = id ? MK_CLASS : prefix ? MK_ITEM : MK_FILE;
    o->prefix = split;
    o->len = n;
    if (id) o->target = *id;
    else null_class(&o->target);
    for (unsigned i = 0; i < split; ++i) o->name[i] = prefix[i];
    for (unsigned i = split; i <= n; ++i) o->name[i] = name[i - split];
    *out = o;
    return 0;
}
static uint32_t mk_new(const uint16_t *name, const Guid *id, void **out) {
    return mk_parts(NULL, name, id, out);
}
// The delimiter participates in display, but only the item identifies
// an entry in the local running object table.
uint32_t WIN(CreateItemMoniker, 12)
CreateItemMoniker(const uint16_t *delimiter, const uint16_t *item, void **out) {
    return mk_parts(delimiter ? delimiter : L"", item, NULL, out);
}
uint32_t WIN(CreateFileMoniker, 8) CreateFileMoniker(const uint16_t *name, void **out) {
    return mk_new(name, NULL, out);
}
uint32_t WIN(CreateClassMoniker, 8) CreateClassMoniker(const Guid *id, void **out) {
    static const uint8_t order[] = {3,2,1,0,5,4,7,6,8,9,10,11,12,13,14,15};
    static const char digits[] = "0123456789ABCDEF";
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!id) return INVALID_ARG;
    uint16_t name[44];
    for (unsigned i = 0; i < 6; ++i) name[i] = "clsid:"[i];
    unsigned n = 6;
    for (unsigned i = 0; i < 16; ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) name[n++] = '-';
        uint8_t b = id->bytes[order[i]];
        name[n++] = digits[b >> 4];
        name[n++] = digits[b & 15];
    }
    name[n++] = ':';
    name[n] = 0;
    return mk_new(name, id, out);
}
uint32_t WIN(MkParseDisplayName, 16)
MkParseDisplayName(void *ctx, const uint16_t *name, uint32_t *used, void **out) {
    if (used) *used = 0;
    if (out) *out = NULL;
    if (!used || !out) return BAD_PTR;
    if (!ctx || !name || !*name) return INVALID_ARG;
    unsigned n = 0;
    while (n < 32768 && name[n]) ++n;
    if (n == 32768) return MK_SYNTAX;
    unsigned i = 0;
    while (i < 6 && i < n && mk_fold(name[i]) == "clsid:"[i]) ++i;
    uint32_t hr;
    if (i == 6) {
        if (n != 42 && !(n == 43 && name[42] == ':')) return MK_SYNTAX;
        uint16_t text[39];
        text[0] = '{';
        for (i = 0; i < 36; ++i) text[i+1] = name[6+i];
        text[37] = '}';
        text[38] = 0;
        Guid id;
        if (parse_class(text, &id)) return MK_SYNTAX;
        hr = CreateClassMoniker(&id, out);
    } else {
        if (n < 3 || mk_fold(name[0]) < 'a' || mk_fold(name[0]) > 'z' || name[1] != ':' ||
            (name[2] != '\\' && name[2] != '/') || GetFileAttributesW(name) == UINT32_MAX)
            return MK_SYNTAX;
        hr = CreateFileMoniker(name, out);
    }
    if (!hr) *used = n;
    return hr;
}

// URL names are inert identities only. Binding does not make network requests.
uint32_t WIN(CreateURLMoniker, 12)
CreateURLMoniker(void *base, const uint16_t *name, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name) return INVALID_ARG;
    unsigned n = 0;
    while (n < 32768 && name[n]) {
        if (name[n] <= 0x20 || name[n] == '\\') return MK_SYNTAX;
        ++n;
    }
    if (n == 32768) return MK_SYNTAX;
    unsigned i = 0;
    while (i < n && i < 4 && mk_fold(name[i]) == "http"[i]) ++i;
    if (i != 4) return base ? NOT_IMPL : MK_SYNTAX;
    if (mk_fold(name[i]) == 's') ++i;
    if (n < i + 4 || name[i] != ':' || name[i+1] != '/' || name[i+2] != '/') return MK_SYNTAX;
    i += 3;
    if (name[i] == '/' || name[i] == '?' || name[i] == '#') return MK_SYNTAX;
    uint32_t hr = mk_new(name, NULL, out);
    if (!hr) ((LocalMoniker *)*out)->kind = MK_URL;
    return hr;
}
uint32_t WIN(MkParseDisplayNameEx, 16)
MkParseDisplayNameEx(void *ctx, const uint16_t *name, uint32_t *used, void **out) {
    uint32_t hr = MkParseDisplayName(ctx, name, used, out);
    if (hr != (uint32_t)MK_SYNTAX) return hr;
    hr = CreateURLMoniker(NULL, name, out);
    if (!hr) *used = ((LocalMoniker *)*out)->len;
    return hr;
}
