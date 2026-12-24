// SPDX-License-Identifier: MIT
// IRecordInfo over any ITypeInfo of a structure. The fields are read once
// through the public methods, so foreign type information works as well.
#include "typelib_file.h"
#include "record_info.h"
#define OLE __declspec(dllexport)

enum { TL_UNSUPPORTED = 0x80028019u, VT_PTR = 26, VT_SAFEARRAY = 27, VT_CARRAY = 28, VT_USERDEFINED = 29, MAX_DEPTH = 16 };

typedef struct {
    u16 *name;
    u32 offset, count, bytes; // elements of a fixed array, one otherwise
    u16 vt;
    int fixed;
    RecordInfo *nested;
} Field;
typedef struct {
    RecordInfo base;
    u32 refs, size, count;
    void *info;
    TypeGuid guid;
    u16 *name;
    Field fields[];
} Record;

typedef struct { void *slot[22]; } InfoMethods;
#define METHOD(p, n) ((*(InfoMethods *const *)(p))->slot[n])
#define CALL(p, n, ...) (((u32 (*)(void *, ...))METHOD(p, n))(p, ##__VA_ARGS__))
void *CoTaskMemAlloc(size_t);
void CoTaskMemFree(void *);
u32 SafeArrayCopy(SafeArray *, SafeArray **);
u32 SafeArrayDestroy(SafeArray *);

static u32 make(void *info, RecordInfo **out, int depth);

static u32 width(u16 vt) {
    if (vt & VT_ARRAY) return 8;
    switch (vt) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT: case 4: case 10: case 25: return 4;
    case 5: case 6: case 7: case 20: case 21: case VT_BSTR: case VT_UNKNOWN: case VT_DISPATCH: return 8;
    case 14: return 16;
    case VT_VARIANT: return sizeof(Variant);
    default: return 0;
    }
}

// What one description means for copying: its VARTYPE and element size.
static u32 classify(void *info, const TypeDesc *d, Field *f, int depth) {
    if (depth > MAX_DEPTH) return TL_BAD_DATA;
    if (d->vt == VT_CARRAY) {
        if (f->fixed) return TL_UNSUPPORTED;
        f->fixed = 1;
        uint64_t total = 1;
        for (u32 i = 0; i < d->array->dims; ++i)
            if ((total *= d->array->bounds[i].count) > INT32_MAX) return TL_BAD_DATA;
        f->count = (u32)total;
        return classify(info, &d->array->element, f, depth + 1);
    }
    if (d->vt == VT_SAFEARRAY) {
        Field element = {.count = 1, .fixed = 1};
        u32 hr = classify(info, d->type, &element, depth + 1);
        if (element.nested) element.nested->vt->release(element.nested);
        f->vt = element.vt | VT_ARRAY;
        f->bytes = 8;
        return hr;
    }
    int pointer = d->vt == VT_PTR;
    if (pointer) d = d->type;
    if (d->vt != VT_USERDEFINED) {
        if (pointer) return TL_UNSUPPORTED; // nobody could free or copy its target
        f->vt = d->vt == 25 ? 10 : d->vt;
        return (f->bytes = width(f->vt)) ? 0 : TL_UNSUPPORTED;
    }
    void *type = NULL;
    TypeAttr *a = NULL;
    u32 hr = CALL(info, 14, d->reference, &type);
    if (!hr) hr = CALL(type, 3, &a);
    if (!hr) {
        u32 kind = a->kind;
        if (pointer && kind == KIND_ALIAS) hr = TL_UNSUPPORTED;
        else if (pointer != (kind == KIND_INTERFACE || kind == KIND_DISPATCH || kind == KIND_CLASS)) hr = TL_UNSUPPORTED;
        else if (pointer) f->vt = kind == KIND_DISPATCH ? VT_DISPATCH : VT_UNKNOWN, f->bytes = 8;
        else if (kind == KIND_ENUM) f->vt = VT_I4, f->bytes = 4;
        else if (kind == KIND_ALIAS) hr = classify(type, &a->alias, f, depth + 1);
        else if (kind == KIND_RECORD) {
            hr = make(type, &f->nested, depth + 1);
            f->vt = VT_RECORD;
            f->bytes = a->size;
        } else hr = TL_UNSUPPORTED;
        CALL(type, 19, a);
    }
    if (type) CALL(type, 2);
    return hr;
}

static u32 record_add(RecordInfo *p) { return __atomic_add_fetch(&((Record *)p)->refs, 1, __ATOMIC_RELAXED); }
static u32 record_release(RecordInfo *p) {
    Record *r = (Record *)p;
    u32 left = __atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    for (u32 i = 0; i < r->count; ++i) {
        SysFreeString(r->fields[i].name);
        if (r->fields[i].nested) r->fields[i].nested->vt->release(r->fields[i].nested);
    }
    SysFreeString(r->name);
    if (r->info) CALL(r->info, 2);
    free(r);
    return 0;
}
static u32 record_query(RecordInfo *p, const void *iid, void **out) {
    static const u32 own[4] = {0x2f, 0, 0xc0, 0x46000000}, unknown[4] = {0, 0, 0xc0, 0x46000000};
    if (!out) return TL_BAD_POINTER;
    *out = NULL;
    if (!iid) return TL_BAD_ARG;
    if (__builtin_memcmp(iid, own, 16) && __builtin_memcmp(iid, unknown, 16)) return TL_NO_INTERFACE;
    record_add(p);
    *out = p;
    return 0;
}

// ---- Values
static void drop(const Field *f, void *at) {
    if (f->nested) f->nested->vt->clear(f->nested, at);
    else if (f->vt & VT_ARRAY) SafeArrayDestroy(*(SafeArray **)at);
    else if (f->vt == VT_BSTR) SysFreeString(*(u16 **)at);
    else if (f->vt == VT_VARIANT) VariantClear(at);
    else if ((f->vt == VT_UNKNOWN || f->vt == VT_DISPATCH) && *(void **)at) CALL(*(void **)at, 2);
    __builtin_memset(at, 0, f->bytes);
}
// The target holds nothing that would have to be released.
static u32 duplicate(const Field *f, void *to, const void *from) {
    __builtin_memset(to, 0, f->bytes);
    if (f->nested) return f->nested->vt->copy(f->nested, from, to);
    if (f->vt & VT_ARRAY) return SafeArrayCopy(*(SafeArray *const *)from, to);
    if (f->vt == VT_VARIANT) return VariantCopy(to, from);
    if (f->vt == VT_BSTR) {
        const u16 *s = *(u16 *const *)from;
        if (s && !(*(u16 **)to = SysAllocStringByteLen((const char *)s, SysStringByteLen(s)))) return TL_NO_MEMORY;
        return 0;
    }
    __builtin_memcpy(to, from, f->bytes);
    if ((f->vt == VT_UNKNOWN || f->vt == VT_DISPATCH) && *(void **)to) CALL(*(void **)to, 1);
    return 0;
}

static u32 record_init(RecordInfo *p, void *data) {
    if (!data) return TL_BAD_ARG;
    __builtin_memset(data, 0, ((Record *)p)->size);
    return 0;
}
static u32 record_clear(RecordInfo *p, void *data) {
    const Record *r = (Record *)p;
    if (!data) return TL_BAD_ARG;
    for (u32 i = 0; i < r->count; ++i)
        for (u32 k = 0; k < r->fields[i].count; ++k)
            drop(r->fields + i, (uint8_t *)data + r->fields[i].offset + (size_t)k * r->fields[i].bytes);
    return 0;
}
static u32 record_copy(RecordInfo *p, const void *from, void *to) {
    const Record *r = (Record *)p;
    if (!from || !to) return TL_BAD_ARG;
    if (from == to) return 0;
    record_clear(p, to);
    u32 hr = 0;
    for (u32 i = 0; i < r->count && !hr; ++i)
        for (u32 k = 0; k < r->fields[i].count && !hr; ++k) {
            size_t at = r->fields[i].offset + (size_t)k * r->fields[i].bytes;
            hr = duplicate(r->fields + i, (uint8_t *)to + at, (const uint8_t *)from + at);
        }
    if (hr) record_clear(p, to);
    return hr;
}
static void *record_create(RecordInfo *p) {
    u32 bytes = ((Record *)p)->size;
    void *data = CoTaskMemAlloc(bytes ? bytes : 1);
    if (data) __builtin_memset(data, 0, bytes);
    return data;
}
static u32 record_create_copy(RecordInfo *p, const void *from, void **out) {
    if (!out || !from) return TL_BAD_ARG;
    if (!(*out = record_create(p))) return TL_NO_MEMORY;
    u32 hr = record_copy(p, from, *out);
    if (hr) CoTaskMemFree(*out), *out = NULL;
    return hr;
}
static u32 record_destroy(RecordInfo *p, void *data) {
    if (!data) return TL_BAD_ARG;
    record_clear(p, data);
    CoTaskMemFree(data);
    return 0;
}

// ---- Description
static u32 record_guid(RecordInfo *p, void *out) {
    if (!out) return TL_BAD_ARG;
    __builtin_memcpy(out, &((Record *)p)->guid, 16);
    return 0;
}
static u32 record_name(RecordInfo *p, u16 **out) {
    if (!out) return TL_BAD_ARG;
    return (*out = SysAllocString(((Record *)p)->name)) ? 0 : TL_NO_MEMORY;
}
static u32 record_size(RecordInfo *p, u32 *out) {
    if (!out) return TL_BAD_ARG;
    *out = ((Record *)p)->size;
    return 0;
}
static u32 record_type(RecordInfo *p, void **out) {
    if (!out) return TL_BAD_ARG;
    *out = ((Record *)p)->info;
    CALL(*out, 1);
    return 0;
}
static u32 record_names(RecordInfo *p, u32 *count, u16 **out) {
    const Record *r = (Record *)p;
    if (!count) return TL_BAD_ARG;
    if (!out) {
        *count = r->count;
        return 0;
    }
    if (*count > r->count) *count = r->count;
    for (u32 i = 0; i < *count; ++i)
        if (!(out[i] = SysAllocString(r->fields[i].name))) {
            while (i--) SysFreeString(out[i]), out[i] = NULL;
            return TL_NO_MEMORY;
        }
    return 0;
}
static int record_matches(RecordInfo *p, RecordInfo *other) {
    const Record *r = (Record *)p;
    TypeGuid id;
    u32 bytes;
    if (!other) return 0;
    if (p == other) return 1;
    return !other->vt->guid(other, &id) && !other->vt->size(other, &bytes) && bytes == r->size &&
           !__builtin_memcmp(&id, &r->guid, 16);
}

// ---- Fields by name
static u32 find(const Record *r, const u16 *name, const Field **out) {
    if (!name) return TL_BAD_ARG;
    for (u32 i = 0; i < r->count; ++i) {
        const u16 *a = r->fields[i].name, *b = name;
        while (*a && *a == *b) ++a, ++b;
        if (*a == *b) {
            *out = r->fields + i;
            return r->fields[i].fixed ? TL_NOT_IMPLEMENTED : 0; // no fixed arrays in a VARIANT
        }
    }
    return TL_UNKNOWN_NAME;
}
static u32 record_get(RecordInfo *p, void *data, const u16 *name, Variant *out) {
    const Field *f;
    if (!data || !out) return TL_BAD_ARG;
    u32 hr = find((Record *)p, name, &f);
    if (hr) return hr;
    const void *at = (uint8_t *)data + f->offset;
    Variant v = {.type = f->vt};
    if (f->nested) {
        hr = f->nested->vt->create_copy(f->nested, at, &v.record.record);
        if (!hr) f->nested->vt->add(v.record.info = f->nested);
    } else if (f->vt == VT_VARIANT) {
        v.type = VT_EMPTY;
        hr = VariantCopy(&v, at);
    } else if (f->vt == 14) { // DECIMAL fills the VARIANT around its type
        __builtin_memcpy(&v, at, 16);
        v.type = 14;
    } else hr = duplicate(f, &v.bits, at);
    if (hr) return hr;
    if ((hr = VariantClear(out))) VariantClear(&v);
    else *out = v;
    return hr;
}
static u32 record_get_direct(RecordInfo *p, void *data, const u16 *name, Variant *out, void **array) {
    const Field *f;
    if (array) *array = NULL;
    if (!data || !out) return TL_BAD_ARG;
    u32 hr = find((Record *)p, name, &f);
    if (!hr) hr = VariantClear(out);
    if (hr) return hr;
    void *at = (uint8_t *)data + f->offset;
    *out = (Variant){.type = f->vt | VT_BYREF, .object = at};
    if (f->nested) out->record.info = f->nested; // borrowed like the data
    return 0;
}
static u32 put(RecordInfo *p, u32 flags, void *data, const u16 *name, Variant *value, int move) {
    const Field *f;
    if (!data || !value || (flags != 4 && flags != 8)) return TL_BAD_ARG;
    u32 hr = find((Record *)p, name, &f);
    if (hr) return hr;
    void *at = (uint8_t *)data + f->offset;
    Variant v = {0};
    if (f->vt == VT_VARIANT) hr = VariantCopyInd(&v, value);
    else if (f->nested || (f->vt & VT_ARRAY)) {
        hr = VariantCopyInd(&v, value);
        if (!hr && (v.type != f->vt || (f->nested && !f->nested->vt->matches(f->nested, v.record.info)))) hr = 0x80020005u;
        if (!hr && f->nested) {
            hr = f->nested->vt->copy(f->nested, v.record.record, at);
            VariantClear(&v);
            if (!hr && move) VariantClear(value);
            return hr;
        }
    } else hr = VariantChangeType(&v, value, 0, f->vt);
    if (hr) {
        VariantClear(&v);
        return hr;
    }
    drop(f, at);
    if (f->vt == VT_VARIANT) __builtin_memcpy(at, &v, sizeof v);
    else if (f->vt == 14) __builtin_memcpy(at, &v, 16), *(u16 *)at = 0;
    else __builtin_memcpy(at, &v.bits, f->bytes);
    if (move) VariantClear(value); // the caller gave its value away
    return 0;
}
static u32 record_put(RecordInfo *p, u32 flags, void *data, const u16 *name, Variant *value) {
    return put(p, flags, data, name, value, 0);
}
static u32 record_put_direct(RecordInfo *p, u32 flags, void *data, const u16 *name, Variant *value) {
    return put(p, flags, data, name, value, 1);
}

static u32 make(void *info, RecordInfo **out, int depth) {
    static const __typeof__(*((RecordInfo *)0)->vt) methods = {
        record_query, record_add, record_release, record_init, record_clear, record_copy, record_guid, record_name,
        record_size, record_type, record_get, record_get_direct, record_put, record_put_direct, record_names,
        record_matches, record_create, record_create_copy, record_destroy
    };
    TypeAttr *a = NULL;
    u32 hr = CALL(info, 3, &a);
    if (hr) return hr;
    if (a->kind == KIND_ALIAS && a->alias.vt == VT_USERDEFINED && depth < MAX_DEPTH) {
        void *target = NULL;
        hr = CALL(info, 14, a->alias.reference, &target);
        CALL(info, 19, a);
        if (hr) return hr;
        hr = make(target, out, depth + 1);
        CALL(target, 2);
        return hr;
    }
    Record *r = NULL;
    if (a->kind != KIND_RECORD || depth > MAX_DEPTH) hr = TL_UNSUPPORTED;
    else if (!(r = malloc(sizeof *r + a->vars * sizeof(Field)))) hr = TL_NO_MEMORY;
    if (!hr) {
        __builtin_memset(r, 0, sizeof *r + a->vars * sizeof(Field));
        r->base.vt = &methods;
        r->refs = 1;
        r->size = a->size;
        r->guid = a->guid;
        r->info = info;
        CALL(info, 1);
        hr = CALL(info, 12, -1, &r->name, NULL, NULL, NULL);
    }
    for (u32 i = 0; !hr && i < a->vars; ++i) {
        VarDesc *v = NULL;
        Field *f = r->fields + i;
        if ((hr = CALL(info, 6, i, &v))) break;
        ++r->count;
        f->offset = v->offset;
        f->count = 1;
        hr = classify(info, &v->type.type, f, depth);
        if (!hr) hr = CALL(info, 12, v->id, &f->name, NULL, NULL, NULL);
        CALL(info, 21, v);
        // Foreign type information must not lead out of the record.
        if (!hr && f->offset + (uint64_t)f->count * f->bytes > r->size) hr = TL_BAD_DATA;
    }
    CALL(info, 19, a);
    if (hr && r) record_release(&r->base);
    if (!hr) *out = &r->base;
    return hr;
}

OLE u32 GetRecordInfoFromTypeInfo(void *info, void **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    return info ? make(info, (RecordInfo **)out, 0) : TL_BAD_ARG;
}
OLE u32 GetRecordInfoFromGuids(const TypeGuid *library, u32 major, u32 minor, u32 locale, const TypeGuid *type, void **out) {
    if (!out || !library || !type) return TL_BAD_ARG;
    *out = NULL;
    TypeLibrary *l;
    void *info = NULL;
    u32 hr = type_library_registered(library, (u16)major, (u16)minor, locale, &l);
    if (hr) return hr;
    hr = CALL(l, 6, type, &info);
    if (!hr) {
        hr = make(info, (RecordInfo **)out, 0);
        CALL(info, 2);
    }
    type_library_release(l);
    return hr;
}
