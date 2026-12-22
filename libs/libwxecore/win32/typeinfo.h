// SPDX-License-Identifier: MIT
// Process-local Automation for the loaded image's embedded Win32 SLTG.
// A file selected by a remote client never supplies callable vtable slots.
#pragma once
int wxe_type_metadata(const void *, void *, unsigned);
typedef struct {
    void *const *vt;
    u32 refs;
    Guid id;
    u16 major, minor;
    u32 count;
} LocalTypeLib;
typedef struct {
    LocalTypeLib base;
    WxeInterface shape;
    const unsigned char *names[WXE_ABI_MAX_SLOTS];
    unsigned char data[8192];
} LocalTypeInfo;
static const Guid tl_iid = {{2,4,2,[8]=0xc0,[15]=0x46}};
static const Guid ti_iid = {{1,4,2,[8]=0xc0,[15]=0x46}};
static void *const tl_methods[13];
static void *const ti_methods[22];

static u32 API tl_add(LocalTypeLib *lib) {
    return __atomic_add_fetch(&lib->refs, 1, __ATOMIC_RELAXED);
}
static u32 API tl_release(LocalTypeLib *lib) {
    u32 refs = __atomic_sub_fetch(&lib->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(lib);
    return refs;
}
static u32 API tl_query(LocalTypeLib *lib, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || (!equal_id(iid, &local_unknown) &&
        !equal_id(iid, lib->vt == ti_methods ? &ti_iid : &tl_iid))) return LOCAL_NO_IID;
    tl_add(lib);
    *out = lib;
    return 0;
}
static u32 API tl_count(LocalTypeLib *lib) { return lib->count; }
static u32 API tl_info(LocalTypeLib *lib, const Guid *iid, LocalTypeInfo **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    LocalTypeInfo *info = malloc(sizeof *info);
    if (!info) return 0x8007000e;
    unsigned char *data = info->data;
    int n = wxe_type_metadata(iid, data, sizeof info->data);
    if (n < 24 || __builtin_memcmp(data, &lib->id, 16)) goto missing;
    u16 major, minor;
    __builtin_memcpy(&major, data + 16, 2);
    __builtin_memcpy(&minor, data + 18, 2);
    if (major != lib->major || minor != lib->minor) goto missing;
    u32 bytes;
    __builtin_memcpy(&bytes, data + 20, 4);
    if (bytes > (u32)n - 24 ||
        !wxe_abi_decode_for(&info->shape, iid, data + 24, bytes, WXE_ABI_TYPEINFO) ||
        wxe_abi_first_slot(&info->shape) != 7) goto missing;
    u32 at = 24 + bytes;
    for (u32 i = 0; i < info->shape.count; ++i) {
        if (at >= (u32)n || !data[at]) goto missing;
        info->names[i] = data + at;
        while (at < (u32)n && data[at]) ++at;
        if (at++ == (u32)n) goto missing;
    }
    if (at != (u32)n) goto missing;
    info->base = (LocalTypeLib){.vt=ti_methods, .refs=1, .id=*iid};
    *out = info;
    return 0;
missing:
    free(info);
    return 0x8002802b; // TYPE_E_ELEMENTNOTFOUND
}

static u16 ti_lower(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static u32 API ti_names(LocalTypeInfo *info, const u16 **names, u32 count, u32 *ids) {
    if (!names || !ids || !count || !names[0]) return INVALID_ARG;
    for (u32 i = 0; i < count; ++i) ids[i] = ~0u;
    for (u32 i = 0; i < info->shape.count; ++i) {
        const unsigned char *a = info->names[i];
        const u16 *b = names[0];
        while (*a && ti_lower(*a) == ti_lower(*b)) { ++a; ++b; }
        if (!*a && !*b) {
            ids[0] = info->shape.methods[i].dispid;
            if (count == 1) return 0;
            break;
        }
    }
    return 0x80020006; // DISP_E_UNKNOWNNAME
}

static u32 API ti_invoke(LocalTypeInfo *info, Object *instance, int member, u16 flags,
                         StaParams *params, Variant *result, StaException *ex, u32 *bad) {
    (void)ex;
    if (!instance || !params || (params->count && !params->values) ||
        params->named_count > params->count) return INVALID_ARG;
    const WxeMethod *method = NULL;
    for (u32 i = 0; i < info->shape.count; ++i) {
        const WxeMethod *m = &info->shape.methods[i];
        if (m->dispid == member && (m->invoke & flags)) { method = m; break; }
    }
    if (!method) return 0x80020003;
    if (params->named_count && !(params->named_count == 1 && params->named &&
        params->named[0] == (u32)-3 && (method->invoke & 12))) return 0x80020007;
    u32 count = method->count;
    int retval = count && method->args[count - 1].flags == 10;
    u32 inputs = count - retval;
    if (params->count > inputs) return 0x8002000e;
    for (u32 i = params->count; i < inputs; ++i)
        if (method->args[i].flags != 17) return 0x8002000e;
    Variant converted[WXE_ABI_MAX_ARGS] = {0}, value = {0};
    uintptr_t args[WXE_ABI_MAX_ARGS];
    u32 hr = 0;
    for (u32 i = 0; i < count; ++i) {
        const WxeParam *p = &method->args[i];
        if (p->flags == 3) {
            // DISPPARAMS is reversed. Only borrow an exact BYREF argument,
            // never a converted temporary whose updates would be lost.
            u32 index = params->count - i - 1;
            const Variant *arg = &params->values[index];
            if (arg->type != (VT_BYREF | p->vt) || !arg->object) {
                if (bad) *bad = index;
                hr = 0x80020005;
                goto done;
            }
            args[i] = U(arg->object);
            continue;
        }
        if (p->vt == VT_VARIANT && p->flags == 10) {
            args[i] = U(&value);
            continue;
        }
        if (p->vt == VT_VARIANT && p->flags == 17) {
            // Omitted positional arguments use VT_ERROR / DISP_E_PARAMNOTFOUND.
            if (i >= params->count) {
                converted[i] = (Variant){.type=10, .number=(int32_t)0x80020004};
            } else {
                u32 index = params->count - i - 1;
                const Variant *arg = &params->values[index];
                if (!sta_scalar(arg->type)) {
                    if (bad) *bad = index;
                    hr = 0x80020005;
                    goto done;
                }
                hr = VariantCopy(&converted[i], arg);
                if (hr) goto done;
            }
            args[i] = U(&converted[i]);
            continue;
        }
        if (!sta_scalar(p->vt)) { hr = NOT_IMPL; goto done; }
        if (i == inputs) {
            value.type = p->vt;
            args[i] = U(&value.bits);
        } else {
            if (p->pointers || p->flags != 1) { hr = NOT_IMPL; goto done; }
            u32 index = params->count - i - 1;
            hr = VariantChangeType(&converted[i], &params->values[index], 0, p->vt);
            if (hr) {
                if (bad) *bad = index;
                goto done;
            }
            args[i] = (u32)converted[i].bits;
        }
    }
    hr = automation_invoke(instance, method, args);
    if (!(hr >> 31) && result) {
        *result = value;
        value = (Variant){0};
    }
done:
    for (u32 i = 0; i < count; ++i) VariantClear(&converted[i]);
    VariantClear(&value);
    return hr;
}

// Preserve stdcall stack sizes for unimplemented reflection operations.
static u32 API tl_no2(void *p, u32 a) { (void)p; (void)a; return NOT_IMPL; }
static u32 API tl_no3(void *p, u32 a, u32 b) { (void)b; return tl_no2(p,a); }
static u32 API tl_no4(void *p, u32 a, u32 b, u32 c) { (void)c; return tl_no3(p,a,b); }
static u32 API tl_no5(void *p, u32 a, u32 b, u32 c, u32 d) { (void)d; return tl_no4(p,a,b,c); }
static u32 API tl_no6(void *p, u32 a, u32 b, u32 c, u32 d, u32 e) { (void)e; return tl_no5(p,a,b,c,d); }
static void *const tl_methods[13] = {
    tl_query, tl_add, tl_release, tl_count, tl_no3, tl_no3, tl_info, tl_no2, tl_no2,
    tl_no6, tl_no4, tl_no6, tl_no2
};
static void *const ti_methods[22] = {
    tl_query, tl_add, tl_release, tl_no2, tl_no2, tl_no3, tl_no3, tl_no5, tl_no3,
    tl_no3, ti_names, ti_invoke, tl_no6, tl_no6, tl_no3, tl_no4, tl_no4, tl_no3,
    tl_no3, tl_no2, tl_no2, tl_no2
};

u32 wxe_load_type_library(const void *id, u16 major, u16 minor, void **out) {
    Guid zero = {0};
    struct { Guid id; u16 major, minor; u32 count; } header;
    if (wxe_type_metadata(&zero, &header, sizeof header) != sizeof header ||
        !equal_id(&header.id, id) || header.major != major || header.minor != minor)
        return 0x8002801d;
    LocalTypeLib *lib = malloc(sizeof *lib);
    if (!lib) return 0x8007000e;
    *lib = (LocalTypeLib){tl_methods, 1, header.id, major, minor, header.count};
    *out = lib;
    return 0;
}

#include "msft_registration.h"
