// SPDX-License-Identifier: MIT
// The classes of SAX in MSXML 6 and what they share. See sax.h.
#include "sax.h"

#define INTERFACE(name, ...) const Id name = {__VA_ARGS__}
INTERFACE(sax_unknown_id, 0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46});
INTERFACE(sax_factory_id, 1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46});
INTERFACE(sax_dispatch_id, 0x20400, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46});
INTERFACE(sax_stream_id, 12, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46});
INTERFACE(sax_sequential_id, 0x0c733a30, 0x2a1c, 0x11ce, {0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d});
INTERFACE(sax_attributes_id, 0xf078abe1, 0x45d2, 0x4832, {0x91, 0xea, 0x44, 0x66, 0xce, 0x2f, 0x25, 0xc9});
INTERFACE(sax_content_id, 0x1545cdfa, 0x9e4e, 0x4497, {0xa8, 0xa4, 0x2b, 0xf7, 0xd0, 0x11, 0x2c, 0x44});
INTERFACE(sax_decl_id, 0x862629ac, 0x771a, 0x47b2, {0x83, 0x37, 0x4e, 0x68, 0x43, 0xc1, 0xbe, 0x90});
INTERFACE(sax_dtd_id, 0xe15c1baf, 0xafb3, 0x4d60, {0x8c, 0x36, 0x19, 0xa8, 0xc4, 0x5d, 0xef, 0xed});
INTERFACE(sax_error_id, 0xa60511c4, 0xccf5, 0x479e, {0x98, 0xa3, 0xdc, 0x8d, 0xc5, 0x45, 0xb7, 0xd0});
INTERFACE(sax_lexical_id, 0x7f85d5f5, 0x47a8, 0x4497, {0xbd, 0xa5, 0x84, 0xba, 0x04, 0x81, 0x9e, 0xa6});
INTERFACE(sax_locator_id, 0x9b7e472a, 0x0de4, 0x4640, {0xbf, 0xf3, 0x84, 0xd3, 0x8a, 0x05, 0x1c, 0x31});
INTERFACE(sax_reader_id, 0xa4f96ed0, 0xf829, 0x476e, {0x81, 0xc0, 0xcd, 0xc7, 0xbd, 0x2a, 0x08, 0x02});
INTERFACE(sax_mx_attributes_id, 0xf10d27cc, 0x3ec0, 0x415c, {0x8e, 0xd8, 0x77, 0xab, 0x1c, 0x5e, 0x72, 0x62});
INTERFACE(sax_writer_id, 0x4d7ff4ba, 0x1565, 0x4ea8, {0x94, 0xe1, 0x6e, 0x72, 0x4a, 0x46, 0xf9, 0x8d});
const u16 sax_empty[1];

int sax_same(const void *a, const Id *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (((const u8 *)a)[i] != ((const u8 *)b)[i]) return 0;
    return 1;
}
u32 sax_length(const u16 *s) {
    u32 n = 0;
    while (s && s[n]) ++n;
    return n;
}
int sax_is(XmlSlice s, const u16 *text) { return xml_equal(s, (XmlSlice){text, sax_length(text)}); }
void sax_drop(void *object) {
    if (object) ((Unknown *)object)->vt->release(object);
}
u32 sax_set_string(u16 **slot, const u16 *s) {
    u16 *copy = SysAllocString(s ? s : sax_empty);
    if (!copy) return NOMEM;
    SysFreeString(*slot);
    *slot = copy;
    return 0;
}

u32 API sax_type_info_count(void *o, u32 *count) {
    (void)o;
    if (!count) return POINTER;
    *count = 0;
    return 0;
}
u32 API sax_type_info(void *o, u32 i, u32 locale, void **out) {
    (void)o, (void)i, (void)locale;
    if (out) *out = NULL;
    return UNSUPPORTED;
}
u32 API sax_names(void *o, const void *iid, u16 **names, u32 n, u32 locale, int *ids) {
    (void)o, (void)iid, (void)names, (void)n, (void)locale, (void)ids;
    return UNSUPPORTED;
}
u32 API sax_invoke(void *o, int id, const void *iid, u32 locale, u16 flags, void *args, void *out, void *info, u32 *bad) {
    (void)o, (void)id, (void)iid, (void)locale, (void)flags, (void)args, (void)out, (void)info, (void)bad;
    return UNSUPPORTED;
}


// Classes {88d96a0c, 0e, 0f-f192-11d4-a65f-0040963251e5}
typedef struct { const void *vt; u32 kind; } Factory;
static u32 API fa_query(void *f, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !(sax_same(iid, &sax_unknown_id) || sax_same(iid, &sax_factory_id))) return iid ? NO_INTERFACE : BAD_ARG;
    *out = f;
    return 0;
}
static u32 API fa_count(void *f) { (void)f; return 1; }
static u32 API fa_create(Factory *f, void *outer, const void *iid, void **out) {
    void *object = NULL;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return 0x80040110u; // CLASS_E_NOAGGREGATION
    if (f->kind == 0x0f) TRY(sax_writer_new(&object));
    else if (f->kind == 0x0e) object = sax_attributes_new(1);
    else object = sax_reader_new();
    if (!object) return NOMEM;
    u32 hr = ((Unknown *)object)->vt->query(object, iid, out);
    sax_drop(object);
    return hr;
}
static u32 API fa_lock(void *f, int on) { (void)f, (void)on; return 0; }
static const void *const factory_methods[] = {fa_query, fa_count, fa_count, fa_create, fa_lock};
u32 wxe_sax_factory(const u8 *id, const void *iid, void **out) {
    static const Id base = {0x88d96a00, 0xf192, 0x11d4, {0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
    static Factory factories[] = {{factory_methods, 0x0c}, {factory_methods, 0x0e}, {factory_methods, 0x0f}};
    for (unsigned i = 1; i < 16; ++i)
        if (id[i] != ((const u8 *)&base)[i]) return NOT_REGISTERED;
    for (unsigned i = 0; i < 3; ++i)
        if (factories[i].kind == id[0]) return fa_query(factories + i, iid, out);
    return NOT_REGISTERED;
}
