// SPDX-License-Identifier: MIT
// ITypeLib2 over a library file, and the texts and values of the file.
#include "typelib_file.h"

int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
u16 wxe_uppercase(u16);
void Sleep(u32);

static void lock(TypeLibrary *l) {
    while (__atomic_exchange_n(&l->lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(TypeLibrary *l) { __atomic_store_n(&l->lock, 0, __ATOMIC_RELEASE); }

// ---- Texts and values
static u16 *wide(TlbSpan s) {
    int n = s.bytes ? MultiByteToWideChar(0, 0, (const char *)s.data, (int)s.bytes, NULL, 0) : 0;
    u16 *out = SysAllocStringLen(NULL, (u32)n);
    if (out && n) MultiByteToWideChar(0, 0, (const char *)s.data, (int)s.bytes, out, n);
    return out;
}
u16 *type_text(const TlbFile *f, u32 name) {
    TlbSpan s;
    return name != TLB_NONE && tlb_name(f, name, &s) ? wide(s) : NULL;
}
u16 *type_string(const TlbFile *f, u32 string) {
    TlbSpan s;
    return string != TLB_NONE && tlb_string(f, string, &s) ? wide(s) : NULL;
}
int type_name_is(const TlbFile *f, u32 name, const u16 *text) {
    TlbSpan s;
    if (name == TLB_NONE || !text || !tlb_name(f, name, &s)) return 0;
    u32 i = 0;
    for (; i < s.bytes && text[i]; ++i)
        if (wxe_uppercase(s.data[i]) != wxe_uppercase(text[i])) return 0;
    return i == s.bytes && !text[i];
}
u32 type_constant(const TlbFile *f, u32 code, Variant *out) {
    TlbValue v;
    *out = (Variant){0};
    if (code == TLB_NONE) return 0;
    if (!tlb_value(f, code, &v)) return TL_BAD_DATA;
    if (v.vt == VT_BSTR) {
        out->string = v.data ? wide((TlbSpan){v.data, v.bytes}) : NULL;
        if (v.bytes && !out->string) return TL_NO_MEMORY;
    } else if (v.data) __builtin_memcpy(&out->bits, v.data, v.bytes);
    else out->bits = v.immediate;
    out->type = (u16)v.vt;
    return 0;
}

// Records of GUID, value and the next record.
static const uint8_t *custom_at(const TlbFile *f, u32 at) {
    TlbSpan s = f->part[TLB_CUSTOM];
    return at != TLB_NONE && at <= s.bytes && s.bytes - at >= 12 ? s.data + at : NULL;
}
u32 type_custom(const TlbFile *f, u32 at, const TypeGuid *id, Variant *out) {
    if (!id || !out) return TL_BAD_ARG;
    *out = (Variant){0};
    const uint8_t *p;
    for (u32 n = 0; n < 4096 && (p = custom_at(f, at)); ++n, at = tlb_u32(p + 8)) {
        const uint8_t *own = tlb_guid(f, tlb_u32(p));
        if (own && !__builtin_memcmp(own, id, 16)) return type_constant(f, tlb_u32(p + 4), out);
    }
    return 0;
}
u32 type_custom_all(const TlbFile *f, u32 at, CustomData *out) {
    if (!out) return TL_BAD_ARG;
    *out = (CustomData){0};
    const uint8_t *p;
    u32 count = 0, from = at;
    while (count < 4096 && (p = custom_at(f, at))) ++count, at = tlb_u32(p + 8);
    if (!count) return 0;
    if (!(out->items = malloc(count * sizeof *out->items))) return TL_NO_MEMORY;
    for (at = from; out->count < count; at = tlb_u32(p + 8)) {
        p = custom_at(f, at);
        const uint8_t *own = tlb_guid(f, tlb_u32(p));
        CustomItem *item = &out->items[out->count++];
        *item = (CustomItem){0};
        if (own) __builtin_memcpy(&item->guid, own, 16);
        type_constant(f, tlb_u32(p + 4), &item->value);
    }
    return 0;
}
__declspec(dllexport) void ClearCustData(CustomData *d) {
    if (!d) return;
    for (u32 i = 0; i < d->count; ++i) VariantClear(&d->items[i].value);
    free(d->items);
    *d = (CustomData){0};
}

// ---- References to other libraries
static u32 import_library(TypeLibrary *l, const TlbImport *m, TypeLibrary **out) {
    lock(l);
    for (u32 i = 0; i < l->imported; ++i)
        if (l->imports[i].file == m->library) {
            type_library_add(*out = l->imports[i].library);
            unlock(l);
            return 0;
        }
    unlock(l);
    u32 hr = type_library_registered((const TypeGuid *)tlb_guid(&l->f, m->library), m->major, m->minor, m->locale, out);
    // A library that is not registered may lie next to this one.
    if (hr && m->file_bytes < 128 && l->path) {
        u16 path[520];
        u32 n = 0, base = 0;
        for (; l->path[n] && n < 380; ++n)
            if ((path[n] = l->path[n]) == '\\') base = n + 1;
        int plain = base != 0;
        for (u32 i = 0; i < m->file_bytes; ++i) {
            path[base + i] = m->file[i];
            plain &= m->file[i] != '\\' && m->file[i] != '/' && m->file[i] != ':';
        }
        path[base + m->file_bytes] = 0;
        if (plain && !type_library_open(path, out)) {
            const uint8_t *id = tlb_guid(&(*out)->f, (*out)->f.guid);
            if (id && !__builtin_memcmp(id, tlb_guid(&l->f, m->library), 16)) hr = 0;
            else {
                type_library_release(*out);
                *out = NULL;
            }
        }
    }
    if (hr) return hr;
    lock(l);
    void *more = malloc((l->imported + 1) * sizeof *l->imports);
    if (more) {
        __builtin_memcpy(more, l->imports, l->imported * sizeof *l->imports);
        free(l->imports);
        l->imports = more;
        l->imports[l->imported].file = m->library;
        l->imports[l->imported++].library = *out;
        type_library_add(*out);
    }
    unlock(l);
    return 0;
}
static u32 type_by_guid(TypeLibrary *l, const void *id, TypeInfoFile **out) {
    for (u32 i = 0; i < l->f.count; ++i) {
        TlbType t;
        const uint8_t *own = tlb_type(&l->f, i, &t) && t.guid != TLB_NONE ? tlb_guid(&l->f, t.guid) : NULL;
        if (own && !__builtin_memcmp(own, id, 16)) return type_info_make(l, i, out);
    }
    return TL_NOT_FOUND;
}
u32 type_library_import(TypeLibrary *l, u32 reference, TypeInfoFile **out) {
    *out = NULL;
    if ((reference & 3) == FOREIGN) {
        lock(l);
        u32 n = reference >> 2;
        TypeLibrary *owner = n < l->foreigners ? l->foreign[n].library : NULL;
        u32 inner = owner ? l->foreign[n].reference : 0;
        unlock(l);
        if (!owner) return TL_NOT_FOUND;
        if (inner & 3) return type_library_import(owner, inner, out);
        u32 number = tlb_local(&owner->f, inner);
        return number == TLB_NONE ? TL_NOT_FOUND : type_info_make(owner, number, out);
    }
    TlbImport m;
    TypeLibrary *other;
    if (!tlb_import(&l->f, reference, &m)) return TL_NOT_FOUND;
    u32 hr = import_library(l, &m, &other);
    if (hr) return hr;
    hr = m.by_guid ? type_by_guid(other, tlb_guid(&l->f, m.type), out) : type_info_make(other, m.type, out);
    type_library_release(other);
    return hr;
}
// A number in this library for a reference that belongs to another one.
u32 type_library_foreign(TypeLibrary *view, TypeLibrary *owner, u32 reference) {
    u32 n;
    lock(view);
    for (n = 0; n < view->foreigners; ++n)
        if (view->foreign[n].library == owner && view->foreign[n].reference == reference) break;
    if (n == view->foreigners) {
        void *more = n < 0x3fffff00 ? malloc((n + 1) * sizeof *view->foreign) : NULL;
        if (!more) n = TLB_NONE;
        else {
            __builtin_memcpy(more, view->foreign, n * sizeof *view->foreign);
            free(view->foreign);
            view->foreign = more;
            view->foreign[n].library = owner;
            view->foreign[n].reference = reference;
            ++view->foreigners;
            type_library_add(owner);
        }
    }
    unlock(view);
    return n == TLB_NONE ? n : n << 2 | FOREIGN;
}

// ---- The object
u32 type_library_add(TypeLibrary *l) { return __atomic_add_fetch(&l->refs, 1, __ATOMIC_RELAXED); }
u32 type_library_release(TypeLibrary *l) {
    u32 refs = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (refs) return refs;
    for (u32 i = 0; i < l->foreigners; ++i) type_library_release(l->foreign[i].library);
    for (u32 i = 0; i < l->imported; ++i) type_library_release(l->imports[i].library);
    free(l->foreign);
    free(l->imports);
    free(l->data);
    free(l->path);
    free(l);
    return 0;
}
static u32 lib_query(TypeLibrary *l, const u32 *iid, void **out) {
    if (!out) return TL_BAD_POINTER;
    *out = NULL;
    if (!iid || iid[1] || iid[2] != 0xc0 || iid[3] != 0x46000000) return TL_NO_INTERFACE;
    if (iid[0] == 0x20403) *out = &l->comp;
    else if (!iid[0] || iid[0] == 0x20402 || iid[0] == 0x20411) *out = l;
    else return TL_NO_INTERFACE;
    type_library_add(l);
    return 0;
}
static u32 lib_count(TypeLibrary *l) { return l->f.count; }
static u32 lib_info(TypeLibrary *l, u32 number, TypeInfoFile **out) {
    return out ? type_info_make(l, number, out) : TL_BAD_ARG;
}
static u32 lib_kind(TypeLibrary *l, u32 number, u32 *out) {
    TlbType t;
    if (!out) return TL_BAD_ARG;
    if (number >= l->f.count) return TL_NOT_FOUND;
    if (!tlb_type(&l->f, number, &t)) return TL_BAD_DATA;
    *out = t.kind == KIND_INTERFACE && t.flags & FLAG_DUAL ? KIND_DISPATCH : t.kind;
    return 0;
}
static u32 lib_by_guid(TypeLibrary *l, const void *id, TypeInfoFile **out) {
    if (!id || !out) return TL_BAD_ARG;
    *out = NULL;
    return type_by_guid(l, id, out);
}
static u32 lib_attr(TypeLibrary *l, LibAttr **out) {
    if (!out) return TL_BAD_ARG;
    LibAttr *a = *out = malloc(sizeof *a);
    if (!a) return TL_NO_MEMORY;
    // Layouts are those of this process, whatever system the file was made for.
    *a = (LibAttr){.locale = l->f.locale, .system = 3, .major = l->f.major, .minor = l->f.minor, .flags = (u16)l->f.flags};
    const uint8_t *id = tlb_guid(&l->f, l->f.guid);
    if (id) __builtin_memcpy(&a->guid, id, 16);
    return 0;
}
static void lib_free(TypeLibrary *l, void *p) {
    (void)l;
    free(p);
}
static u32 lib_docs(TypeLibrary *l, int index, u16 **name, u16 **help, u32 *context, u16 **file) {
    if (index != -1) {
        TypeInfoFile *i;
        u32 hr = index < 0 ? TL_NOT_FOUND : type_info_make(l, (u32)index, &i);
        if (hr) return hr;
        hr = ((u32 (*)(void *, int32_t, u16 **, u16 **, u32 *, u16 **))i->vt[12])(i, -1, name, help, context, file);
        type_info_release(i);
        return hr;
    }
    if (name) *name = type_text(&l->f, l->f.name);
    if (help) *help = type_string(&l->f, l->f.help);
    if (context) *context = l->f.help_context;
    if (file) *file = type_string(&l->f, l->f.help_file);
    return 0;
}
// Calls back for every type or member of that name.
static u32 find_name(TypeLibrary *l, const u16 *name, TypeInfoFile **infos, int32_t *ids, u32 room, u32 *spelled) {
    u32 found = 0;
    for (u32 n = 0; n < l->f.count && found < room; ++n) {
        TlbType t;
        if (!tlb_type(&l->f, n, &t)) continue;
        int32_t id = -1;
        u32 hit = type_name_is(&l->f, t.name, name) ? t.name : TLB_NONE;
        for (u32 k = 0; hit == TLB_NONE && k < (u32)t.funcs + t.vars; ++k) {
            TlbMember m;
            if (!tlb_member(&l->f, &t, k, &m)) break;
            if (type_name_is(&l->f, m.name, name)) hit = m.name, id = (int32_t)m.id;
        }
        if (hit == TLB_NONE) continue;
        *spelled = hit;
        if (infos && type_info_make(l, n, &infos[found])) continue;
        if (ids) ids[found] = id;
        ++found;
    }
    return found;
}
static void respell(TypeLibrary *l, u32 spelled, u16 *name) {
    TlbSpan s;
    if (tlb_name(&l->f, spelled, &s))
        for (u32 i = 0; i < s.bytes && name[i]; ++i) name[i] = s.data[i];
}
static u32 lib_is_name(TypeLibrary *l, u16 *name, u32 hash, int *out) {
    (void)hash;
    if (!name || !out) return TL_BAD_ARG;
    u32 spelled;
    *out = find_name(l, name, NULL, NULL, 1, &spelled) != 0;
    if (*out) respell(l, spelled, name);
    return 0;
}
static u32 lib_find(TypeLibrary *l, u16 *name, u32 hash, TypeInfoFile **infos, int32_t *ids, u16 *count) {
    (void)hash;
    if (!name || !infos || !ids || !count) return TL_BAD_ARG;
    u32 spelled;
    *count = (u16)find_name(l, name, infos, ids, *count, &spelled);
    if (*count) respell(l, spelled, name);
    return 0;
}
static u32 lib_custom(TypeLibrary *l, const TypeGuid *id, Variant *out) { return type_custom(&l->f, l->f.custom, id, out); }
static u32 lib_statistics(TypeLibrary *l, u32 *names, u32 *characters) {
    if (!names) return TL_BAD_ARG;
    *names = tlb_u32(l->f.file.data + 48);
    if (characters) *characters = tlb_u32(l->f.file.data + 52);
    return 0;
}
static u32 lib_docs2(TypeLibrary *l, int index, u32 locale, u16 **help, u32 *context, u16 **file) {
    (void)locale;
    if (file) *file = NULL;
    return lib_docs(l, index, NULL, help, context, NULL);
}
static u32 lib_all(TypeLibrary *l, CustomData *out) { return type_custom_all(&l->f, l->f.custom, out); }

// ---- ITypeComp: global names are the members of modules and enumerations
#define SELF(p) ((TypeLibrary *)((uint8_t *)(p) - offsetof(TypeLibrary, comp)))
static u32 comp_query(void *p, const u32 *iid, void **out) { return lib_query(SELF(p), iid, out); }
static u32 comp_add(void *p) { return type_library_add(SELF(p)); }
static u32 comp_release(void *p) { return type_library_release(SELF(p)); }
static u32 comp_bind(void *p, const u16 *name, u32 hash, u16 flags, void **info, u32 *kind, void **found) {
    (void)hash;
    TypeLibrary *l = SELF(p);
    if (!name || !info || !kind || !found) return TL_BAD_ARG;
    *info = *found = NULL;
    *kind = 0;
    for (u32 n = 0; n < l->f.count; ++n) {
        TypeInfoFile *i;
        TlbType t;
        if (!tlb_type(&l->f, n, &t)) continue;
        int class = t.kind == KIND_CLASS && t.flags & 1; // TYPEFLAG_FAPPOBJECT
        if (t.kind != KIND_MODULE && t.kind != KIND_ENUM && !class) continue;
        if (type_info_make(l, n, &i)) continue;
        u32 hr = 0;
        if (class) {
            // The members of the default interface are global.
            for (u32 b = 0; !hr && !*kind && b < t.bases; ++b) {
                int bits;
                u32 reference;
                TypeInfoFile *face;
                if (((u32 (*)(void *, u32, int *))i->vt[9])(i, b, &bits) || (bits & 3) != 1 ||
                    ((u32 (*)(void *, u32, u32 *))i->vt[8])(i, b, &reference) || type_info_reference(i, reference, &face))
                    continue;
                hr = type_info_bind(face, name, flags, (TypeInfoFile **)info, kind, found);
                type_info_release(face);
            }
        } else hr = type_info_bind(i, name, flags, (TypeInfoFile **)info, kind, found);
        type_info_release(i);
        if (hr || *kind) return hr;
    }
    return 0;
}
static u32 comp_bind_type(void *p, const u16 *name, u32 hash, void **info, void **comp) {
    (void)hash;
    TypeLibrary *l = SELF(p);
    if (!name || !info || !comp) return TL_BAD_ARG;
    *info = *comp = NULL;
    for (u32 n = 0; n < l->f.count; ++n) {
        TlbType t;
        if (tlb_type(&l->f, n, &t) && type_name_is(&l->f, t.name, name))
            return type_info_make(l, n, (TypeInfoFile **)info);
    }
    return 0;
}
static void *const comp_methods[5] = {comp_query, comp_add, comp_release, comp_bind, comp_bind_type};
static u32 lib_comp(TypeLibrary *l, void **out) {
    if (!out) return TL_BAD_ARG;
    type_library_add(l);
    *out = &l->comp;
    return 0;
}
static void *const lib_methods[17] = {
    lib_query, type_library_add, type_library_release, lib_count, lib_info, lib_kind, lib_by_guid, lib_attr, lib_comp,
    lib_docs, lib_is_name, lib_find, lib_free, lib_custom, lib_statistics, lib_docs2, lib_all
};
u32 type_library_make(uint8_t *data, u32 bytes, const u16 *path, TypeLibrary **out) {
    TlbFile f;
    *out = NULL;
    if (!tlb_open(&f, data, bytes)) return TL_UNREADABLE;
    u32 n = 0;
    while (path[n]) ++n;
    TypeLibrary *l = malloc(sizeof *l);
    u16 *copy = malloc((n + 1) * sizeof *copy);
    if (!l || !copy) {
        free(l);
        free(copy);
        return TL_NO_MEMORY;
    }
    __builtin_memcpy(copy, path, (n + 1) * sizeof *copy);
    *l = (TypeLibrary){.vt = lib_methods, .comp = comp_methods, .refs = 1, .f = f, .data = data, .path = copy};
    *out = l;
    return 0;
}
