// SPDX-License-Identifier: MIT
// The MSFT type library inside a module of the running program or in a file
// this program opened by path or registration: the parts of ITypeInfo that a
// class needs to answer its own IDispatch. The metadata comes from
// src/msi/worker.rs, checked and without pointers.
#pragma once
#include "automation_registered.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
int wxe_module_type_metadata(uintptr_t module, const void *iid, void *target, unsigned capacity);
enum {
    TL_ARGS = 12, TL_BYTES = 8192, TL_MISSING = 0x8002802bu,
    IN = 1, OUT = 2, LCID = 4, RETVAL = 8, OPTIONAL = 16
};
typedef struct {
    void *const *vt;
    u32 refs, bytes;
    uint8_t data[]; // library: GUID, versions, type count; type: see below
} TypeObject;
// GUID, versions and method count, then for each method its DISPID, slot,
// INVOKEKIND, argument count, one spare byte, arguments and name. Slot zero
// marks a signature that cannot be called. The high bit of "pointers" marks
// an array of "vt". "words" counts Win32 stack words.
typedef struct { uint8_t vt, flags, pointers, words; } TypeArg;
typedef struct {
    int32_t id;
    uint8_t slot, invoke, count, spare;
    const TypeArg *args;
    const char *name;
} TypeMethod;

static u32 API to_add(TypeObject *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 API to_release(TypeObject *o) {
    u32 refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(o);
    return refs;
}
static void *const type_info_methods[22];
static u32 API to_query(TypeObject *o, const u32 *iid, void **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    u32 own = o->vt == type_info_methods ? 0x20401 : 0x20402;
    if (!iid || iid[1] || iid[2] != 0xc0 || iid[3] != 0x46000000 || (iid[0] && iid[0] != own)) return 0x80004002u;
    to_add(o);
    *out = o;
    return 0;
}

// Without the bytes of a library, use the one inside the module.
typedef struct { uintptr_t module; const void *data; u32 bytes; } TypeSource;
static u32 to_make(TypeSource from, void *const *vt, const void *iid, TypeObject **out) {
    TypeObject *o = malloc(sizeof *o + TL_BYTES);
    if (!o) return NO_MEMORY;
    int n = from.data ? wxe_library_metadata(from.data, from.bytes, iid, 15u, o->data, TL_BYTES)
                      : wxe_module_type_metadata(from.module, iid, o->data, TL_BYTES);
    if (n < 24) {
        free(o);
        return TL_MISSING;
    }
    o->vt = vt;
    o->refs = 1;
    o->bytes = (u32)n;
    *out = o;
    return 0;
}
static int ti_next(const TypeObject *info, u32 *at, TypeMethod *m) {
    u32 left = info->bytes - *at;
    const uint8_t *p = info->data + *at;
    if (left < 8) return 0;
    __builtin_memcpy(m, p, 8);
    u32 n = 8 + (u32)m->count * sizeof(TypeArg);
    if (m->count > TL_ARGS || left <= n) return 0;
    m->args = (const TypeArg *)(p + 8);
    m->name = (const char *)p + n;
    while (n < left && p[n]) ++n;
    if (n == left) return 0;
    *at += n + 1;
    return 1;
}
static u32 ti_same(u32 a, u32 b) {
    if (a >= 'A' && a <= 'Z') a += 32;
    if (b >= 'A' && b <= 'Z') b += 32;
    return a == b;
}
static u32 API ti_names(TypeObject *info, const u16 **names, u32 count, int32_t *ids) {
    if (!names || !ids || !count || !names[0]) return BAD_ARG;
    for (u32 i = 0; i < count; ++i) ids[i] = -1;
    TypeMethod m;
    for (u32 at = 24; ti_next(info, &at, &m);) {
        u32 i = 0;
        while (m.name[i] && ti_same((uint8_t)m.name[i], names[0][i])) ++i;
        if (m.name[i] || names[0][i]) continue;
        ids[0] = m.id;
        if (count == 1) return 0;
        break;
    }
    return 0x80020006u; // DISP_E_UNKNOWNNAME
}

static u32 ti_type(const TypeArg *p) { return p->vt | (p->pointers & 0x80 ? VT_ARRAY : 0); }
static u32 ti_width(u32 vt) {
    if (vt & VT_ARRAY) return sizeof(void *);
    return vt == 16 || vt == 17 ? 1 : vt == 2 || vt == 11 || vt == 18 ? 2 :
           vt == 5 || vt == 6 || vt == 7 || vt == 20 || vt == 21 || vt == 8 || vt == 9 || vt == 13 ? 8 :
           vt == 3 || vt == 4 || vt == 10 || vt == 19 || vt == 22 || vt == 23 ? 4 : 0;
}
#ifdef _M_IX86
// The callee removes its arguments, so restore the stack from a register.
static u32 own_call(void *function, void *self, const uintptr_t *a, u32 count) {
    __asm__ volatile(
        "movl %%esp, %%esi\n"
        "1: testl %%ecx, %%ecx\n"
        "jz 2f\n"
        "pushl -4(%%edx,%%ecx,4)\n"
        "decl %%ecx\n"
        "jmp 1b\n"
        "2: pushl %%edi\n"
        "call *%%eax\n"
        "movl %%esi, %%esp\n"
        : "+a"(function), "+c"(count), "+d"(a) : "D"(self) : "esi", "memory", "cc");
    return (u32)(uintptr_t)function;
}
#else
// The Win64 caller removes the arguments, so unused ones are harmless.
static u32 own_call(void *function, void *self, const uintptr_t *a, u32 count) {
    typedef u32 (*Call)(void *, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t,
                        uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t);
    (void)count;
    return ((Call)function)(self, a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11]);
}
#endif
// EXCEPINFO. A failed method is an exception whose status is its HRESULT.
typedef struct {
    u16 code, reserved;
    u16 *source, *text, *help;
    u32 context;
    void *unused, *fill;
    u32 status;
} TypeError;
static u32 API ti_invoke(TypeObject *info, void *self, int32_t id, u16 flags, Params *params,
                     Variant *result, TypeError *exception, u32 *bad) {
    if (!self || !params || (params->count && !params->args) || params->named > params->count) return BAD_ARG;
    TypeMethod m;
    u32 at = 24, count = params->count, used = 0, hr = 0;
    do {
        if (!ti_next(info, &at, &m)) return 0x80020003u; // DISP_E_MEMBERNOTFOUND
    } while (m.id != id || !(m.invoke & flags));
    if (!m.slot) return NOT_IMPLEMENTED;
#ifdef _M_IX86
    for (u32 i = 0; i < m.count; ++i) {
        u32 words = m.args[i].words;
        if (words != 1 && words != 2 && (words != 4 || m.args[i].vt != VT_VARIANT)) return NOT_IMPLEMENTED;
    }
#endif
    // DISPID_PROPERTYPUT names the new value, which is the last argument.
    if (params->named && !(params->named == 1 && params->ids && params->ids[0] == -3 && (m.invoke & 12)))
        return 0x80020007u; // DISP_E_NONAMEDARGS
    Variant cells[TL_ARGS] = {0}, value = {0};
    uintptr_t a[TL_ARGS] = {0};
    for (u32 i = 0; i < m.count && !hr; ++i) {
        const TypeArg *p = &m.args[i];
        const u32 vt = ti_type(p);
        if (p->flags & LCID) {
            a[i] = 0x400;
            continue;
        }
        if (p->flags & RETVAL) {
            value.type = vt == VT_VARIANT ? VT_EMPTY : vt;
            a[i] = vt == VT_VARIANT ? (uintptr_t)&value : (uintptr_t)&value.bits;
            continue;
        }
        if (used == count) { // Omitted arguments must be optional.
            if (!(p->flags & OPTIONAL) || vt != VT_VARIANT) hr = 0x8002000eu; // DISP_E_BADPARAMCOUNT
            cells[i].type = VT_ERROR;
            cells[i].number = (int32_t)0x80020004u;
            a[i] = (uintptr_t)&cells[i];
            continue;
        }
        u32 index = count - ++used;
        const Variant *arg = &params->args[index];
        u32 plain = arg->type & ~(u32)VT_BYREF;
        if (p->pointers & 0x7f) {
            // Values changed by the method must reach the caller's storage.
            if ((arg->type & VT_BYREF) && arg->object &&
                (plain == vt || (ti_width(plain) == 4 && ti_width(vt) == 4 && plain != VT_R4 && vt != VT_R4)))
                a[i] = (uintptr_t)arg->object;
            else if (vt == VT_VARIANT && !(p->flags & OUT) && !(hr = VariantCopy(&cells[i], arg)))
                a[i] = (uintptr_t)&cells[i];
            else if (!hr) hr = MISMATCH;
        } else if (vt == VT_VARIANT) {
            hr = VariantCopy(&cells[i], arg);
            a[i] = (uintptr_t)&cells[i];
        } else {
            hr = arg->type == vt ? VariantCopy(&cells[i], arg) : WxeVariantChangeType(&cells[i], arg, 0, vt);
            u32 width = ti_width(vt);
            if (width > sizeof a[i]) width = sizeof a[i];
            __builtin_memcpy(&a[i], &cells[i].bits, width);
        }
        if (hr && bad) *bad = index;
    }
    if (!hr && used != count) hr = 0x8002000eu;
    if (!hr) {
#ifdef _M_IX86
        // Values wider than a stack word are passed in place.
        uintptr_t stack[TL_ARGS * 4];
        u32 words = 0;
        for (u32 i = 0; i < m.count; ++i) {
            const void *from = m.args[i].words == 1 ? (void *)&a[i] :
                               m.args[i].words == 2 ? (void *)&cells[i].bits : (void *)&cells[i];
            __builtin_memcpy(stack + words, from, m.args[i].words * sizeof *stack);
            words += m.args[i].words;
        }
#else
        const uintptr_t *stack = a;
        u32 words = m.count;
#endif
        hr = own_call((*(void ***)self)[m.slot], self, stack, words);
        if (hr >> 31) {
            if (exception) *exception = (TypeError){.status = hr};
            hr = 0x80020009u; // DISP_E_EXCEPTION
        } else if (result) {
            *result = value;
            value.type = VT_EMPTY;
        }
    }
    for (u32 i = 0; i < m.count; ++i) VariantClear(&cells[i]);
    if (hr >> 31) value.type = VT_EMPTY; // A failed call returns nothing.
    VariantClear(&value);
    return hr;
}

// Unimplemented reflection. A Win32 callee has to remove its arguments.
#define NONE(n, ...) static u32 API to_none##n(void *self __VA_ARGS__) { (void)self; return NOT_IMPLEMENTED; }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
NONE(1, , void *a)
NONE(2, , void *a, void *b)
NONE(3, , void *a, void *b, void *c)
NONE(4, , void *a, void *b, void *c, void *d)
NONE(5, , void *a, void *b, void *c, void *d, void *e)
#pragma clang diagnostic pop
#undef NONE
static void *const type_info_methods[22] = {
    to_query, to_add, to_release, to_none1, to_none1, to_none2, to_none2, to_none4, to_none2, to_none2,
    ti_names, ti_invoke, to_none5, to_none5, to_none2, to_none3, to_none3, to_none2, to_none2, to_none1,
    to_none1, to_none1
};

// Fails if the library was replaced since its identity was read.
static u32 own_type_info(TypeSource from, const void *library, const void *iid, TypeObject **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    u32 hr = iid ? to_make(from, type_info_methods, iid, out) : BAD_ARG;
    if (!hr && __builtin_memcmp(library, (*out)->data, 20)) {
        to_release(*out);
        *out = NULL;
        hr = TL_MISSING;
    }
    return hr;
}
