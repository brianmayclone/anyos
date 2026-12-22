// SPDX-License-Identifier: MIT
// OLEAUT32 error objects expose a writable and a readable COM interface.
// The IErrorInfo face is also the canonical IUnknown.
typedef struct AutomationError AutomationError;
typedef struct { void *const *vt; AutomationError *object; } ErrorInterface;
struct AutomationError {
    ErrorInterface read, write;
    u32 refs, guid[4], context;
    u16 *source, *description, *file;
};

static u32 __stdcall info_add(ErrorInterface *face) {
    return __atomic_add_fetch(&face->object->refs, 1, __ATOMIC_RELAXED);
}
static u32 __stdcall info_release(ErrorInterface *face) {
    AutomationError *obj = face->object;
    u32 refs = __atomic_sub_fetch(&obj->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        SysFreeString(obj->source);
        SysFreeString(obj->description);
        SysFreeString(obj->file);
        free(obj);
    }
    return refs;
}
static u32 __stdcall info_query(ErrorInterface *face, const u32 *id, ErrorInterface **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    if (!id) return 0x80004003u;
    if (!id[0] && !id[1] && id[2] == 0xc0 && id[3] == 0x46000000)
        *out = &face->object->read;
    else if (id[1] == 0x101b547d && id[2] == 0x0008658e && id[3] == 0x19d12b2b) {
        if (id[0] == 0x1cf2b120) *out = &face->object->read;
        if (id[0] == 0x22f03340) *out = &face->object->write;
    }
    if (!*out) return 0x80004002u;
    info_add(face);
    return 0;
}
static u32 __stdcall info_set_guid(ErrorInterface *face, const u32 *id) {
    if (!id) return 0x80004003u;
    for (unsigned i = 0; i < 4; ++i) face->object->guid[i] = id[i];
    return 0;
}
static u32 __stdcall info_get_guid(ErrorInterface *face, u32 *id) {
    if (!id) return 0x80004003u;
    for (unsigned i = 0; i < 4; ++i) id[i] = face->object->guid[i];
    return 0;
}
static u32 __stdcall info_set_context(ErrorInterface *face, u32 value) {
    face->object->context = value;
    return 0;
}
static u32 __stdcall info_get_context(ErrorInterface *face, u32 *out) {
    if (!out) return 0x80004003u;
    *out = face->object->context;
    return 0;
}
#define INFO_STRING(field) \
    static u32 __stdcall info_set_##field(ErrorInterface *face, const u16 *value) { \
        u16 *copy = SysAllocString(value); \
        if (value && !copy) return 0x8007000eu; \
        SysFreeString(face->object->field); \
        face->object->field = copy; \
        return 0; \
    } \
    static u32 __stdcall info_get_##field(ErrorInterface *face, u16 **out) { \
        if (!out) return 0x80004003u; \
        *out = SysAllocString(face->object->field); \
        return face->object->field && !*out ? 0x8007000eu : 0; \
    }
INFO_STRING(source)
INFO_STRING(description)
INFO_STRING(file)
#undef INFO_STRING

u32 __stdcall CreateErrorInfo(ErrorInterface **out) {
    static void *const reader[] = {info_query, info_add, info_release, info_get_guid,
        info_get_source, info_get_description, info_get_file, info_get_context};
    static void *const writer[] = {info_query, info_add, info_release, info_set_guid,
        info_set_source, info_set_description, info_set_file, info_set_context};
    if (!out) return 0x80004003u;
    *out = NULL;
    AutomationError *obj = malloc(sizeof *obj);
    if (!obj) return 0x8007000eu;
    *obj = (AutomationError){ .read = {reader, obj}, .write = {writer, obj}, .refs = 1 };
    *out = &obj->write;
    return 0;
}
