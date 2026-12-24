// SPDX-License-Identifier: MIT
// ITypeInfo2 over one type of a library file.
#include "typelib_file.h"

typedef struct { uint8_t *base; size_t used; } Room;
// A description and everything it points to is one block. The first pass over
// an empty room only counts.
static void *take(Room *r, size_t bytes) {
    void *p = r->base ? r->base + r->used : NULL;
    r->used += (bytes + 7) & ~(size_t)7;
    return p;
}
static u32 pointer_bytes(const TypeLibrary *l) { return l->f.system == 3 ? 8 : 4; }

static u32 describe(TypeLibrary *view, TypeLibrary *l, Room *r, u32 code, TypeDesc *out, int depth) {
    TlbDesc d;
    TypeDesc scratch;
    if (!out) out = &scratch;
    if (depth > 32 || !tlb_desc(&l->f, code, &d)) return TL_BAD_DATA;
    out->bits = 0;
    out->vt = (u16)d.vt;
    if (d.immediate) return 0;
    if (d.vt == 26 || d.vt == 27) { // pointer, SAFEARRAY
        TypeDesc *to = take(r, sizeof *to);
        out->type = to;
        return describe(view, l, r, d.value, to, depth + 1);
    }
    if (d.vt == 28) { // fixed array
        TlbArray a;
        if (!tlb_array(&l->f, d.value, &a) || a.dims > 64) return TL_BAD_DATA;
        ArrayDesc *to = take(r, sizeof *to + a.dims * sizeof(SafeBound));
        out->array = to;
        if (to) {
            to->dims = (u16)a.dims;
            for (u32 i = 0; i < a.dims; ++i)
                to->bounds[i] = (SafeBound){tlb_u32(a.bounds + 8 * i), (int32_t)tlb_u32(a.bounds + 8 * i + 4)};
        }
        return describe(view, l, r, a.element, to ? &to->element : NULL, depth + 1);
    }
    if (d.vt == 29) {
        out->reference = view == l ? d.value : type_library_foreign(view, l, d.value);
        if (out->reference == TLB_NONE) return TL_NO_MEMORY;
    }
    return 0;
}

// ---- Sizes. A Win32 library describes other record layouts than this process.
static u32 layout(TypeInfoFile *i, u32 stop, u32 *align, int depth);
static u32 measure(TypeInfoFile *i, u32 code, u32 *align, int depth) {
    TlbDesc d;
    *align = 1;
    if (depth > 16 || !tlb_desc(&i->library->f, code, &d)) return 0;
    u32 n = 0;
    switch (d.vt) {
    case 16: case 17: n = 1; break;
    case 2: case 11: case 18: n = 2; break;
    case 3: case 4: case 10: case 19: case 22: case 23: case 25: n = 4; break;
    case 5: case 6: case 7: case 20: case 21: case 8: case 9: case 13: case 26: case 27: case 30: case 31: case 37: case 38:
        n = 8;
        break;
    case 12: *align = 8; return 24;
    case 14: *align = 8; return 16;
    case 28: {
        TlbArray a;
        if (!tlb_array(&i->library->f, d.value, &a)) return 0;
        n = measure(i, a.element, align, depth + 1);
        for (u32 k = 0; k < a.dims; ++k) n *= tlb_u32(a.bounds + 8 * k);
        return n;
    }
    case 29: {
        TypeInfoFile *t;
        if (type_info_reference(i, d.value, &t)) return 0;
        if (t->t.kind == KIND_ENUM) *align = n = 4;
        else if (t->t.kind == KIND_ALIAS) n = measure(t, t->t.link, align, depth + 1);
        else if (t->t.kind == KIND_RECORD || t->t.kind == KIND_UNION) n = layout(t, TLB_NONE, align, depth + 1);
        else *align = n = 8;
        type_info_release(t);
        return n;
    }
    }
    if (n) *align = n;
    return n;
}
// The size of a record, or the offset of one field.
static u32 layout(TypeInfoFile *i, u32 stop, u32 *align, int depth) {
    u32 at = 0, most = 0, widest = 1, pack = i->t.align ? i->t.align : 8;
    for (u32 n = 0; n < i->t.vars; ++n) {
        TlbMember m;
        TlbVariable v;
        if (!tlb_member(&i->library->f, &i->t, i->t.funcs + n, &m) || !tlb_variable(&m, &v)) return 0;
        u32 own, bytes = measure(i, v.type, &own, depth + 1);
        if (own > pack) own = pack;
        if (own > widest) widest = own;
        u32 start = i->t.kind == KIND_UNION ? 0 : (at + own - 1) & ~(own - 1);
        if (n == stop) return start;
        at = start + bytes;
        if (at > most) most = at;
    }
    if (align) *align = widest;
    return (most + widest - 1) & ~(widest - 1);
}

// ---- IUnknown
u32 type_info_make(TypeLibrary *l, u32 number, TypeInfoFile **out);
static u32 info_add(TypeInfoFile *i) { return __atomic_add_fetch(&i->refs, 1, __ATOMIC_RELAXED); }
u32 type_info_release(TypeInfoFile *i) {
    u32 refs = __atomic_sub_fetch(&i->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        type_library_release(i->library);
        free(i);
    }
    return refs;
}
static u32 info_query(TypeInfoFile *i, const u32 *iid, void **out) {
    if (!out) return TL_BAD_POINTER;
    *out = NULL;
    if (!iid || iid[1] || iid[2] != 0xc0 || iid[3] != 0x46000000) return TL_NO_INTERFACE;
    if (iid[0] == 0x20403) *out = &i->comp;
    else if (!iid[0] || iid[0] == 0x20401 || iid[0] == 0x20412) *out = i;
    else return TL_NO_INTERFACE;
    info_add(i);
    return 0;
}

// ---- The type itself
static u32 base_slots(const TypeInfoFile *i) {
    u32 all = i->t.table / pointer_bytes(i->library);
    return all > i->t.funcs ? all - i->t.funcs : 0;
}
u32 type_info_functions(const TypeInfoFile *i) {
    // The dispinterface of a dual interface shows the inherited functions too.
    return i->dispatch && i->t.flags & FLAG_DUAL ? base_slots(i) + i->t.funcs : i->t.funcs;
}
static u32 kind_of(const TypeInfoFile *i) {
    return i->dispatch ? KIND_DISPATCH : i->t.kind == KIND_DISPATCH ? KIND_INTERFACE : i->t.kind;
}
static u32 info_attr(TypeInfoFile *i, TypeAttr **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    Room r = {0};
    u32 kind = kind_of(i), hr = 0;
    for (int pass = 0; pass < 2; ++pass) {
        r.used = 0;
        TypeAttr *a = take(&r, sizeof *a);
        if (kind == KIND_ALIAS && (hr = describe(i->library, i->library, &r, i->t.link, a ? &a->alias : NULL, 0))) {
            free(r.base);
            return hr;
        }
        if (!pass) {
            if (!(r.base = malloc(r.used))) return TL_NO_MEMORY;
            __builtin_memset(r.base, 0, r.used);
            continue;
        }
        const uint8_t *id = i->t.guid == TLB_NONE ? NULL : tlb_guid(&i->library->f, i->t.guid);
        if (id) __builtin_memcpy(&a->guid, id, 16);
        a->locale = i->library->f.locale;
        a->constructor = a->destructor = -1;
        a->kind = kind;
        a->funcs = (u16)type_info_functions(i);
        a->vars = i->t.vars;
        a->bases = i->dispatch ? 1 : kind == KIND_INTERFACE ? i->t.link != TLB_NONE : i->t.bases;
        a->table = (u16)(i->dispatch ? 7 * 8 : i->t.table / pointer_bytes(i->library) * 8);
        a->flags = (u16)i->t.flags;
        a->major = i->t.major;
        a->minor = i->t.minor;
        a->align = (u16)i->t.align;
        a->size = i->t.size;
        if (kind == KIND_INTERFACE || kind == KIND_DISPATCH || kind == KIND_CLASS) a->size = a->align = 8;
        else if (i->library->f.system != 3 && (kind == KIND_RECORD || kind == KIND_UNION)) {
            u32 align;
            a->size = layout(i, TLB_NONE, &align, 0);
            a->align = (u16)align;
        } else if (i->library->f.system != 3 && kind == KIND_ALIAS) {
            u32 align;
            a->size = measure(i, i->t.link, &align, 0);
            a->align = (u16)align;
        }
        *out = a;
    }
    return 0;
}
static void info_free(TypeInfoFile *i, void *p) {
    (void)i;
    free(p);
}

// ---- Functions
u32 type_info_base(TypeInfoFile *i, TypeInfoFile **out) {
    *out = NULL;
    if ((i->t.kind != KIND_INTERFACE && i->t.kind != KIND_DISPATCH) || i->t.link == TLB_NONE) return TL_NOT_FOUND;
    u32 hr = type_info_reference(i, i->t.link, out);
    if (!hr && (*out)->t.kind != KIND_INTERFACE && (*out)->t.kind != KIND_DISPATCH) {
        type_info_release(*out);
        *out = NULL;
        hr = TL_BAD_DATA;
    }
    return hr;
}

static u32 fill_function(TypeLibrary *view, TypeInfoFile *i, u32 index, int dispatch, FuncDesc **out) {
    TypeLibrary *l = i->library;
    TlbMember m;
    TlbFunction fn;
    if (!tlb_member(&l->f, &i->t, index, &m) || !tlb_function(&m, &fn)) return TL_BAD_DATA;
    // A dual interface seen through IDispatch returns its [retval] argument
    // instead of an HRESULT and does not mention the locale.
    int convert = dispatch && i->t.flags & FLAG_DUAL && fn.kind != 4;
    TlbDesc result;
    int status = tlb_desc(&l->f, fn.result, &result) && result.immediate && result.vt == 25;
    Room r = {0};
    FuncDesc *d = NULL;
    u32 hr = 0;
    for (int pass = 0; pass < 2 && !hr; ++pass) {
        r.used = 0;
        d = take(&r, sizeof *d);
        ElemDesc *params = take(&r, (fn.params ? fn.params : 1) * sizeof *params);
        u32 count = 0, returned = fn.result;
        for (u32 n = 0; n < fn.params && !hr; ++n) {
            TlbArgument a = tlb_argument(&fn, n);
            if (convert && a.flags & 4) continue;
            if (convert && status && a.flags & 8) {
                TlbDesc p;
                if (!tlb_desc(&l->f, a.type, &p)) hr = TL_BAD_DATA;
                // An immediate pointer type carries its target in the value.
                returned = p.vt == 26 && !p.immediate ? p.value : a.type;
                continue;
            }
            ElemDesc *e = params ? &params[count] : NULL;
            hr = describe(view, l, &r, a.type, e ? &e->type : NULL, 0);
            if (e) e->flags = (u16)a.flags;
            if (!hr && a.flags & 0x20) {
                DefaultValue *v = take(&r, sizeof *v);
                if (v) {
                    v->bytes = sizeof *v;
                    e->initial = v;
                    hr = type_constant(&l->f, a.value, &v->value);
                }
            }
            ++count;
        }
        if (convert && status && returned == fn.result) {
            if (d) d->result.type.vt = 24; // void
        } else if (!hr) hr = describe(view, l, &r, returned, d ? &d->result.type : NULL, 0);
        if (!pass) {
            if (hr) return hr;
            if (!(r.base = malloc(r.used))) return TL_NO_MEMORY;
            __builtin_memset(r.base, 0, r.used);
            continue;
        }
        d->id = (int32_t)m.id;
        d->params = params;
        d->count = (int16_t)count;
        d->optional = (int16_t)fn.optional;
        d->kind = dispatch ? 4 : fn.kind;
        d->invoke = fn.invoke;
        d->convention = fn.convention;
        d->offset = (int16_t)(fn.offset / pointer_bytes(l) * 8);
        d->flags = (u16)fn.flags;
    }
    if (hr) {
        type_info_free_function(i, d);
        return hr;
    }
    *out = d;
    return 0;
}
u32 type_info_function(TypeInfoFile *i, u32 index, FuncDesc **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    if (index >= type_info_functions(i)) return TL_NOT_FOUND;
    TypeInfoFile *at = i;
    u32 hr = 0;
    info_add(at);
    if (i->dispatch && i->t.flags & FLAG_DUAL)
        for (int depth = 0; !hr && index < base_slots(at); ++depth) {
            TypeInfoFile *base;
            hr = depth < 32 ? type_info_base(at, &base) : TL_BAD_DATA;
            if (hr) break;
            type_info_release(at);
            at = base;
        }
    if (!hr) {
        u32 own = i->dispatch && i->t.flags & FLAG_DUAL ? index - base_slots(at) : index;
        hr = own < at->t.funcs ? fill_function(i->library, at, own, i->dispatch, out) : TL_BAD_DATA;
        // Slots of IUnknown and IDispatch cannot be called through Invoke.
        if (!hr && at != i && index < 7) (*out)->flags |= 1;
    }
    type_info_release(at);
    return hr;
}
void type_info_free_function(TypeInfoFile *i, FuncDesc *d) {
    (void)i;
    if (!d) return;
    for (int n = 0; n < d->count; ++n)
        if (d->params[n].initial) VariantClear(&d->params[n].initial->value);
    free(d);
}

// ---- Variables
static u32 info_variable(TypeInfoFile *i, u32 index, VarDesc **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    if (index >= i->t.vars) return TL_NOT_FOUND;
    TypeLibrary *l = i->library;
    TlbMember m;
    TlbVariable v;
    if (!tlb_member(&l->f, &i->t, i->t.funcs + index, &m) || !tlb_variable(&m, &v)) return TL_BAD_DATA;
    Room r = {0};
    for (int pass = 0; pass < 2; ++pass) {
        r.used = 0;
        VarDesc *d = take(&r, sizeof *d);
        Variant *constant = v.kind == 2 ? take(&r, sizeof *constant) : NULL;
        u32 hr = describe(l, l, &r, v.type, d ? &d->type.type : NULL, 0);
        if (!pass) {
            if (hr) return hr;
            if (!(r.base = malloc(r.used))) return TL_NO_MEMORY;
            __builtin_memset(r.base, 0, r.used);
            continue;
        }
        d->id = (int32_t)m.id;
        d->flags = (u16)v.flags;
        d->kind = v.kind;
        if (v.kind == 2) {
            d->constant = constant;
            hr = type_constant(&l->f, v.value, constant);
        } else {
            int foreign = l->f.system != 3 && (i->t.kind == KIND_RECORD || i->t.kind == KIND_UNION);
            d->offset = foreign ? layout(i, index, NULL, 0) : v.value;
        }
        if (hr) {
            free(d);
            return hr;
        }
        *out = d;
    }
    return 0;
}
static void info_free_variable(TypeInfoFile *i, VarDesc *d) {
    (void)i;
    if (d && d->kind == 2) VariantClear(d->constant);
    free(d);
}

// ---- Names
static int member_by_id(TypeInfoFile *i, int32_t id, u32 *index, TlbMember *m) {
    for (u32 n = 0; n < (u32)i->t.funcs + i->t.vars; ++n)
        if (tlb_member(&i->library->f, &i->t, n, m) && (int32_t)m->id == id) {
            *index = n;
            return 1;
        }
    return 0;
}
static u32 info_names(TypeInfoFile *i, int32_t id, u16 **names, u32 room, u32 *count) {
    if (!names || !count) return TL_BAD_ARG;
    *count = 0;
    for (u32 n = 0; n < room; ++n) names[n] = NULL;
    TlbMember m;
    u32 index;
    if (!member_by_id(i, id, &index, &m)) {
        TypeInfoFile *base;
        if (type_info_base(i, &base)) return TL_NOT_FOUND;
        u32 hr = info_names(base, id, names, room, count);
        type_info_release(base);
        return hr;
    }
    if (room) names[(*count)++] = type_text(&i->library->f, m.name);
    TlbFunction fn;
    if (index < i->t.funcs && tlb_function(&m, &fn))
        for (u32 n = 0; n < fn.params && *count < room; ++n) {
            u32 name = tlb_argument(&fn, n).name;
            if (name == TLB_NONE) break; // the new value of a property
            names[(*count)++] = type_text(&i->library->f, name);
        }
    return 0;
}
static u32 info_ids(TypeInfoFile *i, const u16 **names, u32 count, int32_t *ids) {
    if (!names || !ids || !count || !names[0]) return TL_BAD_ARG;
    for (u32 n = 0; n < count; ++n) ids[n] = -1;
    const TlbFile *f = &i->library->f;
    for (u32 n = 0; n < (u32)i->t.funcs + i->t.vars; ++n) {
        TlbMember m;
        TlbFunction fn;
        if (!tlb_member(f, &i->t, n, &m) || !type_name_is(f, m.name, names[0])) continue;
        ids[0] = (int32_t)m.id;
        u32 hr = 0;
        int function = n < i->t.funcs && tlb_function(&m, &fn);
        for (u32 k = 1; k < count; ++k) {
            for (u32 p = 0; function && ids[k] < 0 && p < fn.params; ++p)
                if (type_name_is(f, tlb_argument(&fn, p).name, names[k])) ids[k] = (int32_t)p;
            if (ids[k] < 0) hr = TL_UNKNOWN_NAME;
        }
        return hr;
    }
    TypeInfoFile *base;
    if (type_info_base(i, &base)) return TL_UNKNOWN_NAME;
    u32 hr = info_ids(base, names, count, ids);
    type_info_release(base);
    return hr;
}
static u32 info_docs(TypeInfoFile *i, int32_t id, u16 **name, u16 **help, u32 *context, u16 **file) {
    const TlbFile *f = &i->library->f;
    if (name) *name = NULL;
    if (help) *help = NULL;
    if (context) *context = 0;
    if (file) *file = NULL;
    u32 named = i->t.name, text = i->t.help, number = i->t.help_context;
    if (id != -1) {
        TlbMember m;
        u32 index;
        if (!member_by_id(i, id, &index, &m)) {
            TypeInfoFile *base;
            if (type_info_base(i, &base)) return TL_NOT_FOUND;
            u32 hr = info_docs(base, id, name, help, context, file);
            type_info_release(base);
            return hr;
        }
        TlbFunction fn;
        TlbVariable v;
        named = m.name;
        text = TLB_NONE;
        number = 0;
        if (index < i->t.funcs && tlb_function(&m, &fn)) text = fn.help, number = fn.help_context;
        else if (index >= i->t.funcs && tlb_variable(&m, &v)) text = v.help, number = v.help_context;
    }
    if (name) *name = type_text(f, named);
    if (help) *help = type_string(f, text);
    if (context) *context = number;
    if (file) *file = type_string(f, f->help_file);
    return 0;
}

// ---- Other types
static u32 info_base_reference(TypeInfoFile *i, u32 index, u32 *out) {
    if (!out) return TL_BAD_ARG;
    const TlbFile *f = &i->library->f;
    int interface = i->t.kind == KIND_INTERFACE || i->t.kind == KIND_DISPATCH;
    if (index == UINT32_MAX) {
        if (!interface || !(i->t.flags & FLAG_DUAL)) return TL_NOT_FOUND;
        *out = OTHER_VIEW;
        return 0;
    }
    if (interface) {
        if (index || (i->t.link == TLB_NONE && !i->dispatch)) return TL_NOT_FOUND;
        *out = i->t.link;
        if (!i->dispatch) return 0;
        // A dispinterface always extends IDispatch.
        static const uint8_t dispatch[16] = {0, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46};
        for (u32 at = 0; at + 12 <= f->part[TLB_IMPORTS].bytes; at += 12) {
            TlbImport m;
            if (tlb_import(f, at | 1, &m) && m.by_guid && !__builtin_memcmp(tlb_guid(f, m.type), dispatch, 16)) {
                *out = at | 1;
                break;
            }
        }
        return *out == TLB_NONE ? TL_NOT_FOUND : 0;
    }
    if (i->t.kind != KIND_CLASS || index >= i->t.bases) return TL_NOT_FOUND;
    TlbReference r = {.next = i->t.link};
    for (u32 n = 0; n <= index; ++n)
        if (!tlb_reference(f, r.next, &r)) return TL_BAD_DATA;
    *out = r.type;
    return 0;
}
static u32 info_base_flags(TypeInfoFile *i, u32 index, int *out) {
    if (!out) return TL_BAD_ARG;
    *out = 0;
    if (i->t.kind != KIND_CLASS) return index ? TL_NOT_FOUND : 0;
    if (index >= i->t.bases) return TL_NOT_FOUND;
    TlbReference r = {.next = i->t.link};
    for (u32 n = 0; n <= index; ++n)
        if (!tlb_reference(&i->library->f, r.next, &r)) return TL_BAD_DATA;
    *out = (int)r.flags;
    return 0;
}
u32 type_info_reference(TypeInfoFile *i, u32 reference, TypeInfoFile **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    if (reference == OTHER_VIEW) {
        u32 hr = i->t.flags & FLAG_DUAL ? type_info_make(i->library, i->number, out) : TL_NOT_FOUND;
        if (!hr) (*out)->dispatch = !i->dispatch;
        return hr;
    }
    if (reference & 3) return type_library_import(i->library, reference, out);
    u32 number = tlb_local(&i->library->f, reference);
    return number == TLB_NONE ? TL_NOT_FOUND : type_info_make(i->library, number, out);
}
static u32 info_library(TypeInfoFile *i, void **library, u32 *index) {
    if (!library && !index) return TL_BAD_ARG;
    if (library) {
        type_library_add(i->library);
        *library = i->library;
    }
    if (index) *index = i->number;
    return 0;
}

// ---- Entry points, instances
static u32 info_entry(TypeInfoFile *i, int32_t id, u32 invoke, u16 **dll, u16 **name, u16 *ordinal) {
    if (dll) *dll = NULL;
    if (name) *name = NULL;
    if (ordinal) *ordinal = 0;
    if (i->t.kind != KIND_MODULE) return TL_BAD_KIND;
    for (u32 n = 0; n < i->t.funcs; ++n) {
        TlbMember m;
        TlbFunction fn;
        if (!tlb_member(&i->library->f, &i->t, n, &m) || (int32_t)m.id != id || !tlb_function(&m, &fn) ||
            (invoke && fn.invoke != invoke)) continue;
        if (dll) *dll = type_string(&i->library->f, i->t.link);
        if (fn.numeric) {
            if (ordinal) *ordinal = (u16)fn.entry;
        } else if (name) *name = type_string(&i->library->f, fn.entry);
        return 0;
    }
    return TL_NOT_FOUND;
}
uintptr_t LoadLibraryW(const u16 *);
void *GetProcAddress(uintptr_t, const char *);
static u32 info_address(TypeInfoFile *i, int32_t id, u32 invoke, void **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    u16 *dll, *name, ordinal;
    char text[256];
    u32 hr = info_entry(i, id, invoke, &dll, &name, &ordinal), n = 0;
    if (hr) return hr;
    uintptr_t module = dll ? LoadLibraryW(dll) : 0;
    for (; name && name[n] && n < 255; ++n) text[n] = (char)name[n];
    text[n] = 0;
    *out = module ? GetProcAddress(module, name ? text : (const char *)(uintptr_t)ordinal) : NULL;
    SysFreeString(dll);
    SysFreeString(name);
    return *out ? 0 : module ? 0x8002802fu : TL_UNREADABLE; // TYPE_E_DLLFUNCTIONNOTFOUND
}
u32 CoCreateInstance(const void *, void *, u32, const void *, void **);
static u32 info_create(TypeInfoFile *i, void *outer, const void *iid, void **out) {
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    const uint8_t *id = i->t.kind == KIND_CLASS && i->t.guid != TLB_NONE ? tlb_guid(&i->library->f, i->t.guid) : NULL;
    return id ? CoCreateInstance(id, outer, 21, iid, out) : TL_BAD_KIND;
}
static u32 info_mops(TypeInfoFile *i, int32_t id, u16 **out) {
    (void)i, (void)id;
    if (!out) return TL_BAD_ARG;
    *out = NULL;
    return 0;
}

// ---- ITypeInfo2
static u32 info_kind(TypeInfoFile *i, u32 *out) {
    if (!out) return TL_BAD_ARG;
    *out = kind_of(i);
    return 0;
}
static u32 info_flags(TypeInfoFile *i, u32 *out) {
    if (!out) return TL_BAD_ARG;
    *out = i->t.flags;
    return 0;
}
static u32 info_function_index(TypeInfoFile *i, int32_t id, u32 invoke, u32 *out) {
    if (!out) return TL_BAD_ARG;
    u32 shown = type_info_functions(i) - i->t.funcs;
    for (u32 n = 0; n < i->t.funcs; ++n) {
        TlbMember m;
        TlbFunction fn;
        if (tlb_member(&i->library->f, &i->t, n, &m) && (int32_t)m.id == id && tlb_function(&m, &fn) &&
            (!invoke || fn.invoke & invoke)) {
            *out = shown + n;
            return 0;
        }
    }
    return TL_NOT_FOUND;
}
static u32 info_variable_index(TypeInfoFile *i, int32_t id, u32 *out) {
    if (!out) return TL_BAD_ARG;
    for (u32 n = 0; n < i->t.vars; ++n) {
        TlbMember m;
        if (tlb_member(&i->library->f, &i->t, i->t.funcs + n, &m) && (int32_t)m.id == id) {
            *out = n;
            return 0;
        }
    }
    return TL_NOT_FOUND;
}
static u32 member_custom(TypeInfoFile *i, u32 index, int variable) {
    TlbMember m;
    TlbFunction fn;
    TlbVariable v;
    u32 hidden = variable ? 0 : type_info_functions(i) - i->t.funcs;
    if (index < hidden || index - hidden >= (u32)(variable ? i->t.vars : i->t.funcs)) return TLB_NONE;
    if (!tlb_member(&i->library->f, &i->t, index - hidden + (variable ? i->t.funcs : 0), &m)) return TLB_NONE;
    return variable ? tlb_variable(&m, &v) ? v.custom : TLB_NONE : tlb_function(&m, &fn) ? fn.custom : TLB_NONE;
}
static u32 base_custom(TypeInfoFile *i, u32 index) {
    TlbReference r = {.next = i->t.link, .custom = TLB_NONE};
    if (i->t.kind != KIND_CLASS || index >= i->t.bases) return TLB_NONE;
    for (u32 n = 0; n <= index; ++n)
        if (!tlb_reference(&i->library->f, r.next, &r)) return TLB_NONE;
    return r.custom;
}
#define FILE_OF(i) (&(i)->library->f)
static u32 info_custom(TypeInfoFile *i, const TypeGuid *id, Variant *out) {
    return type_custom(FILE_OF(i), i->t.custom, id, out);
}
static u32 info_function_custom(TypeInfoFile *i, u32 n, const TypeGuid *id, Variant *out) {
    return type_custom(FILE_OF(i), member_custom(i, n, 0), id, out);
}
static u32 info_param_custom(TypeInfoFile *i, u32 n, u32 p, const TypeGuid *id, Variant *out) {
    (void)n, (void)p;
    return type_custom(FILE_OF(i), TLB_NONE, id, out);
}
static u32 info_variable_custom(TypeInfoFile *i, u32 n, const TypeGuid *id, Variant *out) {
    return type_custom(FILE_OF(i), member_custom(i, n, 1), id, out);
}
static u32 info_base_custom(TypeInfoFile *i, u32 n, const TypeGuid *id, Variant *out) {
    return type_custom(FILE_OF(i), base_custom(i, n), id, out);
}
static u32 info_docs2(TypeInfoFile *i, int32_t id, u32 locale, u16 **help, u32 *context, u16 **file) {
    (void)locale;
    if (file) *file = NULL;
    return info_docs(i, id, NULL, help, context, NULL);
}
static u32 info_all(TypeInfoFile *i, CustomData *out) { return type_custom_all(FILE_OF(i), i->t.custom, out); }
static u32 info_function_all(TypeInfoFile *i, u32 n, CustomData *out) {
    return type_custom_all(FILE_OF(i), member_custom(i, n, 0), out);
}
static u32 info_param_all(TypeInfoFile *i, u32 n, u32 p, CustomData *out) {
    (void)n, (void)p;
    return type_custom_all(FILE_OF(i), TLB_NONE, out);
}
static u32 info_variable_all(TypeInfoFile *i, u32 n, CustomData *out) {
    return type_custom_all(FILE_OF(i), member_custom(i, n, 1), out);
}
static u32 info_base_all(TypeInfoFile *i, u32 n, CustomData *out) {
    return type_custom_all(FILE_OF(i), base_custom(i, n), out);
}

// ---- ITypeComp
#define SELF(p) ((TypeInfoFile *)((uint8_t *)(p) - offsetof(TypeInfoFile, comp)))
static u32 comp_query(void *p, const u32 *iid, void **out) { return info_query(SELF(p), iid, out); }
static u32 comp_add(void *p) { return info_add(SELF(p)); }
static u32 comp_release(void *p) { return type_info_release(SELF(p)); }
u32 type_info_bind(TypeInfoFile *i, const u16 *name, u16 flags, TypeInfoFile **info, u32 *kind, void **found) {
    const TlbFile *f = &i->library->f;
    u32 shown = type_info_functions(i) - i->t.funcs;
    *info = NULL;
    *kind = 0;
    *found = NULL;
    for (u32 n = 0; n < (u32)i->t.funcs + i->t.vars; ++n) {
        TlbMember m;
        TlbFunction fn;
        if (!tlb_member(f, &i->t, n, &m) || !type_name_is(f, m.name, name)) continue;
        int function = n < i->t.funcs;
        if (function && (!tlb_function(&m, &fn) || (flags && !(fn.invoke & flags)))) continue;
        if (!function && flags && !(flags & 2)) continue;
        u32 hr = function ? type_info_function(i, shown + n, (FuncDesc **)found)
                          : info_variable(i, n - i->t.funcs, (VarDesc **)found);
        if (hr) return hr;
        *kind = function ? 1 : 2;
        info_add(*info = i);
        return 0;
    }
    TypeInfoFile *base;
    if (type_info_base(i, &base)) return 0; // not found is no error
    u32 hr = type_info_bind(base, name, flags, info, kind, found);
    type_info_release(base);
    return hr;
}
static u32 comp_bind(void *p, const u16 *name, u32 hash, u16 flags, void **info, u32 *kind, void **found) {
    (void)hash;
    return name && info && kind && found ? type_info_bind(SELF(p), name, flags, (TypeInfoFile **)info, kind, found)
                                         : TL_BAD_ARG;
}
static u32 comp_bind_type(void *p, const u16 *name, u32 hash, void **info, void **comp) {
    (void)p, (void)hash;
    if (!name || !info || !comp) return TL_BAD_ARG;
    *info = *comp = NULL;
    return 0;
}
static void *const comp_methods[5] = {comp_query, comp_add, comp_release, comp_bind, comp_bind_type};
static u32 info_comp(TypeInfoFile *i, void **out) {
    if (!out) return TL_BAD_ARG;
    info_add(i);
    *out = &i->comp;
    return 0;
}

static void *const info_methods[37] = {
    info_query, info_add, type_info_release, info_attr, info_comp, type_info_function, info_variable, info_names,
    info_base_reference, info_base_flags, info_ids, type_info_invoke, info_docs, info_entry, type_info_reference,
    info_address, info_create, info_mops, info_library, info_free, type_info_free_function, info_free_variable,
    info_kind, info_flags, info_function_index, info_variable_index, info_custom, info_function_custom,
    info_param_custom, info_variable_custom, info_base_custom, info_docs2, info_all, info_function_all,
    info_param_all, info_variable_all, info_base_all
};
u32 type_info_make(TypeLibrary *l, u32 number, TypeInfoFile **out) {
    TlbType t;
    *out = NULL;
    if (number >= l->f.count) return TL_NOT_FOUND;
    if (!tlb_type(&l->f, number, &t)) return TL_BAD_DATA;
    TypeInfoFile *i = malloc(sizeof *i);
    if (!i) return TL_NO_MEMORY;
    *i = (TypeInfoFile){info_methods, comp_methods, 1, number, l, t,
                        t.kind == KIND_DISPATCH || (t.kind == KIND_INTERFACE && t.flags & FLAG_DUAL)};
    type_library_add(l);
    *out = i;
    return 0;
}
