// SPDX-License-Identifier: MIT
// ITypeInfo::Invoke: a call of IDispatch turned into the call of a method in
// the virtual table that the type library describes.
#include "typelib_file.h"
#define OLE __declspec(dllexport)

enum {
    WORDS = 24, BAD_COUNT = 0x8002000eu, MISMATCH = 0x80020005u, NOT_OPTIONAL = 0x8002000fu, NO_PARAM = 0x80020004u,
    RAISED = 0x80020009u, P_IN = 1, P_OUT = 2, P_LCID = 4, P_RETVAL = 8, P_OPTIONAL = 16, P_DEFAULT = 32,
    VT_R4 = 4, VT_R8 = 5, VT_DATE = 7, VT_ERROR = 10, VT_DECIMAL = 14, VT_VOID = 24, VT_HRESULT = 25,
    VT_PTR = 26, VT_SAFEARRAY = 27, VT_USERDEFINED = 29, NEW_VALUE = -3
};
typedef struct { Variant *args; int32_t *ids; u32 count, named; } Params;
typedef struct {
    u16 code, reserved;
    u16 *source, *text, *help;
    u32 context;
    void *unused, *fill;
    u32 status;
} Exception;
uint64_t wxe_ndr_invoke(void *target, const uint64_t *words, u32 count); // proxy64.asm
u32 GetErrorInfo(u32, void **);
extern SafeArray *SafeArrayCreateVector(u16, int32_t, u32);

// ---- DispCallFunc
OLE u32 DispCallFunc(void *self, uintptr_t offset, u32 convention, u16 result, u32 count, const u16 *types,
                     Variant **args, Variant *out) {
    uint64_t words[25] = {0};
    Variant cells[WORDS];
    u32 used = 0;
    (void)convention; // x64 has one
    if (!out || count > WORDS - 1 || (count && (!types || !args))) return TL_BAD_ARG;
    void *target = self ? *(void **)(*(uint8_t **)self + offset) : (void *)offset;
    if (self) words[used++] = (uintptr_t)self;
    if (result == VT_VARIANT) words[used++] = (uintptr_t)out;
    for (u32 i = 0; i < count; ++i) {
        if (!args[i]) return TL_BAD_ARG;
        // Values above eight bytes are passed as the address of a copy.
        if (types[i] == VT_VARIANT || types[i] == VT_DECIMAL) {
            cells[i] = *args[i];
            words[used++] = (uintptr_t)&cells[i];
        } else words[used++] = args[i]->bits;
    }
    if (result == VT_VARIANT) {
        wxe_ndr_invoke(target, words, used);
        return 0;
    }
    *out = (Variant){0};
    if (result == VT_R4) {
        float f = ((float (*)(void *, const uint64_t *, u32))(void *)wxe_ndr_invoke)(target, words, used);
        __builtin_memcpy(&out->bits, &f, 4);
    } else if (result == VT_R8 || result == VT_DATE) {
        double d = ((double (*)(void *, const uint64_t *, u32))(void *)wxe_ndr_invoke)(target, words, used);
        __builtin_memcpy(&out->bits, &d, 8);
    } else out->bits = wxe_ndr_invoke(target, words, used);
    out->type = result == VT_VOID ? VT_EMPTY : result == VT_HRESULT ? VT_ERROR : result;
    return 0;
}

// ---- Types of arguments as VARIANT types
typedef struct { u16 vt; int typed; TypeGuid iid; } Shape;
static u32 shape_of(TypeInfoFile *i, const TypeDesc *t, Shape *s, int depth) {
    *s = (Shape){0};
    if (depth > 16) return TL_BAD_DATA;
    if (t->vt == VT_PTR) {
        u32 hr = shape_of(i, t->type, s, depth + 1);
        if (hr) return hr;
        if (s->typed == 1) { // a pointer to an interface is the object
            s->typed = 2;
            return 0;
        }
        if (s->vt & VT_BYREF) return TL_NOT_IMPLEMENTED;
        s->vt |= VT_BYREF;
        return 0;
    }
    if (t->vt == VT_SAFEARRAY) {
        u32 hr = shape_of(i, t->type, s, depth + 1);
        s->vt = (u16)(s->vt & ~VT_BYREF) | VT_ARRAY;
        s->typed = 0;
        return hr;
    }
    if (t->vt != VT_USERDEFINED) {
        s->vt = t->vt == VT_INT ? VT_I4 : t->vt == VT_UINT ? VT_UI4 : t->vt == VT_HRESULT ? VT_ERROR : t->vt;
        return s->vt == VT_VOID || s->vt > 24 ? TL_NOT_IMPLEMENTED : 0;
    }
    TypeInfoFile *type;
    u32 hr = type_info_reference(i, t->reference, &type);
    if (hr) return hr;
    TypeAttr *a = NULL;
    switch (type->t.kind) {
    case KIND_ENUM: s->vt = VT_I4; break;
    case KIND_ALIAS:
        hr = ((u32 (*)(void *, TypeAttr **))type->vt[3])(type, &a);
        if (!hr) hr = shape_of(type, &a->alias, s, depth + 1);
        free(a);
        break;
    case KIND_INTERFACE: case KIND_DISPATCH: case KIND_CLASS:
        s->vt = type->dispatch || type->t.kind == KIND_CLASS ? VT_DISPATCH : VT_UNKNOWN;
        s->typed = 1;
        if (type->t.kind != KIND_CLASS && type->t.guid != TLB_NONE) {
            const uint8_t *id = tlb_guid(&type->library->f, type->t.guid);
            if (id) __builtin_memcpy(&s->iid, id, 16);
        }
        break;
    default: hr = TL_NOT_IMPLEMENTED; // records
    }
    type_info_release(type);
    return hr;
}

static u32 query(void *object, const TypeGuid *iid, void **out) {
    return ((u32 (*)(void *, const void *, void **))(*(void ***)object)[0])(object, iid, out);
}
// One argument as a word. The cell owns what had to be converted.
static u32 convert(const Shape *s, u32 flags, Variant *arg, Variant *cell, uint64_t *word) {
    u16 base = s->vt & ~VT_BYREF;
    if (s->vt & VT_BYREF) {
        if (base == VT_VARIANT) {
            *word = (uintptr_t)(arg->type == (VT_VARIANT | VT_BYREF) ? arg->object : arg);
            return 0;
        }
        if (arg->type == s->vt || (arg->type & VT_BYREF && s->typed && (arg->type & ~VT_BYREF) >= VT_DISPATCH &&
                                   ((arg->type & ~VT_BYREF) == VT_DISPATCH || (arg->type & ~VT_BYREF) == VT_UNKNOWN)) ||
            (arg->type == (VT_INT | VT_BYREF) && base == VT_I4) || (arg->type == (VT_UINT | VT_BYREF) && base == VT_UI4)) {
            *word = (uintptr_t)arg->object;
            return arg->object ? 0 : MISMATCH;
        }
        if (arg->type == base) {
            *word = (uintptr_t)&arg->bits;
            return 0;
        }
        if (!(flags & P_IN) && flags & P_OUT && arg->type != VT_EMPTY) return MISMATCH;
        u32 hr = arg->type == VT_EMPTY ? 0 : VariantChangeType(cell, arg, 0, base);
        *word = (uintptr_t)&cell->bits;
        return hr;
    }
    if (base == VT_VARIANT) {
        u32 hr = arg->type == (VT_VARIANT | VT_BYREF) ? VariantCopyInd(cell, arg) : VariantCopy(cell, arg);
        *word = (uintptr_t)cell;
        return hr;
    }
    Variant plain = {0};
    u32 hr = VariantCopyInd(&plain, arg);
    if (hr) return hr;
    if (s->typed || base == VT_DISPATCH || base == VT_UNKNOWN) {
        static const TypeGuid none = {0}, dispatch = {0x20400, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                              unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
        const TypeGuid *iid = s->typed && __builtin_memcmp(&s->iid, &none, 16) ? &s->iid
                              : base == VT_DISPATCH ? &dispatch : &unknown;
        cell->type = base;
        if ((plain.type != VT_DISPATCH && plain.type != VT_UNKNOWN && plain.type != VT_EMPTY && plain.type != VT_NULL) ||
            (plain.object && plain.type >= VT_DISPATCH && query(plain.object, iid, &cell->object))) {
            *cell = (Variant){0};
            hr = MISMATCH;
        }
    } else if (base == VT_DECIMAL) {
        hr = VariantChangeType(cell, &plain, 0, base);
        *word = (uintptr_t)cell;
        VariantClear(&plain);
        return hr;
    } else if (plain.type == base) hr = VariantCopy(cell, &plain);
    else hr = VariantChangeType(cell, &plain, 0, base);
    VariantClear(&plain);
    *word = cell->bits;
    return hr;
}

static u32 raise(u32 status, Exception *e) {
    void *info = NULL;
    if (!e) return RAISED;
    *e = (Exception){.status = status};
    if (!GetErrorInfo(0, &info) && info) {
        void **vt = *(void ***)info;
        ((u32 (*)(void *, u16 **))vt[4])(info, &e->source);
        ((u32 (*)(void *, u16 **))vt[5])(info, &e->text);
        ((u32 (*)(void *, u16 **))vt[6])(info, &e->help);
        ((u32 (*)(void *, u32 *))vt[7])(info, &e->context);
        ((u32 (*)(void *))vt[2])(info);
    }
    return RAISED;
}
static u32 dispatch_invoke(void *object, int32_t id, u16 flags, Params *p, Variant *result, void *e, u32 *bad) {
    static const TypeGuid none = {0};
    return ((u32 (*)(void *, int32_t, const void *, u32, u16, Params *, Variant *, void *, u32 *))(*(void ***)object)[6])(
        object, id, &none, 0x400, flags, p, result, e, bad);
}

static u32 call(TypeInfoFile *i, FuncDesc *d, void *self, u16 flags, Params *p, Variant *result, Exception *e, u32 *bad) {
    uint64_t words[25] = {(uintptr_t)self};
    Variant cells[WORDS] = {0}, value = {0};
    Variant *given[WORDS];
    u32 hr = 0, places = 0, used = 0;
    int returns = 0;
    if (d->count < 0 || d->count >= WORDS) return TL_NOT_IMPLEMENTED;
    for (int n = 0; n < d->count; ++n)
        if (!(d->params[n].flags & (P_LCID | P_RETVAL))) ++places;
    int list = d->optional == -1 && places; // the last parameter takes the rest
    u32 plain = p->count - p->named;
    __builtin_memset(given, 0, sizeof given);
    for (u32 n = 0; n < p->named; ++n) {
        int32_t at = p->ids[n] == NEW_VALUE && d->invoke & 12 ? (int32_t)places - 1 : p->ids[n];
        if (at < 0 || (u32)at >= places || given[at]) {
            if (bad) *bad = n;
            return NO_PARAM;
        }
        given[at] = &p->args[n];
    }
    if (!list && plain > places) {
        // An indexed read of a property without arguments applies to its value.
        if (places || !(d->invoke & 2) || !(flags & 2) || !result) return BAD_COUNT;
        Params nothing = {0};
        Variant object = {0};
        hr = call(i, d, self, flags, &nothing, &object, e, bad);
        if (hr) return hr;
        hr = object.type == VT_DISPATCH && object.object
                 ? dispatch_invoke(object.object, 0, flags, p, result, e, bad) : BAD_COUNT;
        VariantClear(&object);
        return hr;
    }
    for (u32 n = 0; n < plain && n < places - (u32)list; ++n) {
        if (given[n]) return BAD_COUNT;
        given[n] = &p->args[p->count - 1 - n];
    }
    for (int n = 0; n < d->count && !hr; ++n) {
        ElemDesc *param = &d->params[n];
        uint64_t *word = &words[n + 1];
        Shape s;
        if (param->flags & P_LCID) {
            *word = tlb_u32(i->library->f.file.data + 12); // the language of the library
            continue;
        }
        if ((hr = shape_of(i, &param->type, &s, 0))) break;
        if (param->flags & P_RETVAL) {
            if (!(s.vt & VT_BYREF)) hr = TL_BAD_DATA;
            value.type = (s.vt & ~VT_BYREF) == VT_VARIANT ? VT_EMPTY : s.vt & ~VT_BYREF;
            *word = (s.vt & ~VT_BYREF) == VT_VARIANT ? (uintptr_t)&value : (uintptr_t)&value.bits;
            returns = 1;
            continue;
        }
        u32 place = used++;
        Variant *arg = given[place];
        if (list && used == places) {
            u32 rest = plain > place ? plain - place : 0;
            SafeArray *array = SafeArrayCreateVector(VT_VARIANT, 0, rest);
            if (!array) hr = TL_NO_MEMORY;
            for (u32 k = 0; k < rest && !hr; ++k) hr = VariantCopy((Variant *)array->data + k, &p->args[plain - place - 1 - k + p->named]);
            cells[n].type = VT_ARRAY | VT_VARIANT;
            cells[n].object = array;
            *word = s.vt & VT_BYREF ? (uintptr_t)&cells[n].object : (uintptr_t)array;
            continue;
        }
        if (arg && arg->type == VT_ERROR && (u32)arg->number == NO_PARAM && s.vt != VT_VARIANT) arg = NULL;
        if (!arg && param->initial) arg = &param->initial->value;
        if (arg) hr = convert(&s, param->flags, arg, &cells[n], word);
        else if ((s.vt & ~VT_BYREF) == VT_VARIANT && param->flags & P_OPTIONAL) {
            cells[n].type = VT_ERROR;
            cells[n].number = (int32_t)NO_PARAM;
            *word = (uintptr_t)&cells[n];
        } else if (param->flags & P_OPTIONAL) *word = s.vt & VT_BYREF ? (uintptr_t)&cells[n].bits : 0;
        else hr = p->count < places ? BAD_COUNT : NOT_OPTIONAL;
        if (hr && bad && given[place]) *bad = (u32)(given[place] - p->args);
    }
    if (!hr) {
        void *target = (*(void ***)self)[(u16)d->offset / 8];
        u16 type = d->result.type.vt;
        if (type == VT_HRESULT) {
            hr = (u32)wxe_ndr_invoke(target, words, (u32)d->count + 1);
            if (hr >> 31) hr = raise(hr, e);
            else hr = 0;
        } else {
            Shape s = {.vt = VT_VOID};
            Variant direct;
            if (type != VT_VOID) hr = shape_of(i, &d->result.type, &s, 0);
            if (!hr && s.vt == VT_VARIANT) hr = TL_NOT_IMPLEMENTED;
            Variant *args[WORDS];
            u16 types[WORDS];
            Variant raw[WORDS];
            for (int n = 0; n < d->count; ++n) {
                raw[n].bits = words[n + 1];
                types[n] = VT_UI1; // already a word
                args[n] = &raw[n];
            }
            if (!hr) hr = DispCallFunc(self, (u16)d->offset, 4, s.vt, (u32)d->count, types, args, &direct);
            if (!hr && !returns) value = direct;
        }
    }
    for (int n = 0; n < d->count; ++n) VariantClear(&cells[n]);
    if (hr) {
        if (hr != RAISED) value.type = VT_EMPTY;
        return hr;
    }
    if (result) {
        *result = value;
        return 0;
    }
    VariantClear(&value);
    return 0;
}

u32 type_info_invoke(TypeInfoFile *i, void *self, int32_t id, u16 flags, void *params, Variant *result, void *e, u32 *bad) {
    Params *p = params;
    if (!self || !p || (p->count && !p->args) || p->named > p->count || (p->named && !p->ids)) return TL_BAD_ARG;
    if (i->t.kind != KIND_INTERFACE && i->t.kind != KIND_DISPATCH) return TL_BAD_KIND;
    if (i->t.kind == KIND_DISPATCH && !(i->t.flags & FLAG_DUAL)) {
        // "dispinterface X { interface Y; }" has the virtual table of Y. An
        // object may answer IDispatch::Invoke with this very function.
        TypeInfoFile *table;
        if (!i->t.funcs && !i->t.vars && !type_info_base(i, &table)) {
            if (table->t.kind == KIND_INTERFACE && table->t.funcs) {
                u32 hr = type_info_invoke(table, self, id, flags, params, result, e, bad);
                type_info_release(table);
                return hr;
            }
            type_info_release(table);
        }
        // Only the object itself knows how any other dispinterface is called.
        return dispatch_invoke(self, id, flags, p, result, e, bad);
    }
    for (u32 n = 0; n < i->t.funcs; ++n) {
        TlbMember m;
        TlbFunction fn;
        if (!tlb_member(&i->library->f, &i->t, n, &m) || (int32_t)m.id != id || !tlb_function(&m, &fn) ||
            !(fn.invoke & flags)) continue;
        // Describe it as a method of the virtual table.
        TypeInfoFile table = *i;
        FuncDesc *d;
        table.dispatch = 0;
        u32 hr = type_info_function(&table, n, &d);
        if (hr) return hr;
        hr = call(i, d, self, flags, p, result, e, bad);
        type_info_free_function(i, d);
        return hr;
    }
    TypeInfoFile *base;
    if (type_info_base(i, &base)) return TL_NO_MEMBER;
    u32 hr = base->t.funcs && base->t.guid != TLB_NONE && base->t.flags & (FLAG_DUAL | 0x100)
                 ? type_info_invoke(base, self, id, flags, params, result, e, bad) : TL_NO_MEMBER;
    type_info_release(base);
    return hr;
}
