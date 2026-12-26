// SPDX-License-Identifier: MIT
// IDispatch between processes: see dispatch_rpc.h. Both sides are this file,
// so the messages have a form of their own around the VARIANTs.
#include "dispatcher.h"
#include "automation.h"
#include "rpc.h"
#include "user_marshal.h"
#include "dispatch_rpc.h"
#include "system_proxy.h"

#define API __stdcall
u32 API VARIANT_UserSize(u32 *, u32, Variant *);
uintptr_t API VARIANT_UserMarshal(u32 *, uint8_t *, Variant *);
uintptr_t API VARIANT_UserUnmarshal(u32 *, uint8_t *, Variant *);
u32 wxe_com_pack(void *object, const void *iid, uint8_t *data);
u32 wxe_com_unpack(const uint8_t *data, void **object);

enum {
    NO_MEMORY = 0x8007000eu, BAD_DATA = 0x800706f7u, BAD_POINTER = 0x80004003u, INVALID = 0x80070057u,
    NO_INTERFACE = 0x80004002u, GONE = 0x80010108u, BAD_TYPE = 0x80020008u, // DISP_E_BADVARTYPE
    NOT_FOUND = 0x80020004u, MISMATCH = 0x80020005u, EXCEPTION = 0x80020009u,
    HAS_RESULT = 1, HAS_EXCEPTION = 2, HAS_BAD = 4, MOST = 1024,
    COUNT = 3, INFO, NAMES, INVOKE
};
typedef struct {
    u32 (API *query)(void *, const void *, void **);
    u32 (API *add)(void *);
    u32 (API *release)(void *);
} Methods;
typedef struct { const Methods *vt; } Object;
typedef struct { Variant *args; int32_t *named; u32 count, names; } Arguments; // DISPPARAMS
typedef struct Exception { // EXCEPINFO
    u16 code, reserved;
    u16 *text[3]; // source, description, help file
    u32 help;
    void *more;
    u32 (API *fill)(struct Exception *);
    u32 error;
} Exception;
_Static_assert(sizeof(Exception) == (sizeof(void *) == 8 ? 64 : 32), "EXCEPINFO");
typedef struct {
    Methods base;
    u32 (API *count)(void *, u32 *);
    u32 (API *info)(void *, u32, u32, void **);
    u32 (API *names)(void *, const void *, u16 **, u32, u32, int32_t *);
    u32 (API *invoke)(void *, int32_t, const void *, u32, u16, Arguments *, Variant *, Exception *, u32 *);
} DispatchMethods;
typedef struct { const DispatchMethods *vt; } Dispatch;

static const uint8_t iid_type_info[16] = {1, 4, 2, [8] = 0xc0, [15] = 0x46};

// ---- Messages
static void align(ProxyStream *s) { wxe_stream_take(s, -s->pos & 7); }
static void pad(ProxyStream *s, u32 n) {
    uint8_t *p = wxe_stream_take(s, n);
    if (p) __builtin_memset(p, 0, n);
}
void wxe_dispatch_put_value(ProxyStream *s, void *variant) {
    Variant *v = variant;
    u32 flags = 0;
    pad(s, -s->pos & 7);
    const u32 end = s->error ? 0 : VARIANT_UserSize(&flags, s->pos, v);
    if (s->error) return;
    if (!end) s->error = BAD_TYPE;
    else if (end > s->size) s->error = NO_MEMORY;
    else {
        uintptr_t at = VARIANT_UserMarshal(&flags, s->data + s->pos, v);
        if (at) s->pos = (u32)(at - (uintptr_t)s->data);
        else s->error = BAD_TYPE;
    }
}
void wxe_dispatch_get_value(ProxyStream *s, void *variant) {
    Variant *v = variant;
    u32 flags = 0;
    align(s);
    if (s->error) return;
    UserLimit limit = {.flags = &flags, .end = s->data + s->size};
    wxe_user_limit_push(&limit);
    uintptr_t at = VARIANT_UserUnmarshal(&flags, s->data + s->pos, v);
    wxe_user_limit_pop(&limit);
    if (at) s->pos = (u32)(at - (uintptr_t)s->data);
    else s->error = BAD_DATA;
}
void wxe_dispatch_put_text(ProxyStream *s, u16 *text) {
    Variant v = {.type = text ? VT_BSTR : VT_EMPTY};
    if (text) v.string = text;
    wxe_dispatch_put_value(s, &v);
}
u16 *wxe_dispatch_get_text(ProxyStream *s) {
    Variant v = {0};
    wxe_dispatch_get_value(s, &v);
    if (v.type == VT_BSTR) return v.string;
    VariantClear(&v);
    return NULL;
}

// A VT_BYREF argument travels as the value behind it, there and back.
static u32 width_of(u16 type) {
    switch (type) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT: case 4: case 10: return 4;
    case 5: case 6: case 7: case 20: case 21: return 8;
    case VT_BSTR: case VT_DISPATCH: case VT_UNKNOWN: return sizeof(void *);
    }
    return 0;
}
static int load(Variant *to, const Variant *ref) { // borrows, never cleared
    const u16 type = ref->type & ~VT_BYREF;
    if (!ref->object) return 0;
    if (type == VT_VARIANT) {
        *to = *(const Variant *)ref->object;
        return !(to->type & VT_BYREF);
    }
    *to = (Variant){.type = type};
    if (!width_of(type)) return 0;
    __builtin_memcpy(&to->bits, ref->object, width_of(type));
    return 1;
}
static void store(const Variant *ref, Variant *from) { // moves
    const u16 type = ref->type & ~VT_BYREF;
    Variant old;
    if (type != VT_VARIANT && from->type != type) {
        VariantClear(from);
        return;
    }
    if (!load(&old, ref)) old.type = VT_EMPTY;
    if (type == VT_VARIANT) *(Variant *)ref->object = *from;
    else __builtin_memcpy(ref->object, &from->bits, width_of(type));
    VariantClear(&old);
}

// ---- Client
u32 wxe_dispatch_count(void *c, const void *iid, u32 *n) {
    RPC_MESSAGE m;
    ProxyStream out = wxe_proxy_begin(), in;
    if (!n) out.error = BAD_POINTER;
    u32 hr = wxe_proxy_transact(c, iid, COUNT, &out, &m, &in);
    if (n) *n = 0;
    if (hr) return hr;
    hr = wxe_stream_get(&in);
    *n = wxe_stream_get(&in);
    wxe_proxy_end(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_info(void *c, const void *iid, u32 i, u32 lcid, void **info) {
    RPC_MESSAGE m;
    ProxyStream out = wxe_proxy_begin(), in;
    if (!info) out.error = BAD_POINTER;
    else *info = NULL;
    wxe_stream_put(&out, i);
    wxe_stream_put(&out, lcid);
    u32 hr = wxe_proxy_transact(c, iid, INFO, &out, &m, &in);
    if (hr) return hr;
    hr = wxe_stream_get(&in);
    if (!(hr >> 31) && wxe_stream_get(&in)) {
        uint8_t *p = wxe_stream_take(&in, WXE_COM_REFERENCE);
        if (p) in.error = wxe_com_unpack(p, info);
    }
    wxe_proxy_end(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_names(void *c, const void *iid, const void *reserved, u16 **names, u32 n, u32 lcid, int32_t *ids) {
    static const uint8_t none[16];
    RPC_MESSAGE m;
    ProxyStream out = wxe_proxy_begin(), in;
    if (!names || !ids) out.error = BAD_POINTER;
    else if (!n || n > MOST) out.error = INVALID;
    wxe_stream_put(&out, n);
    wxe_stream_put(&out, lcid);
    uint8_t *id = wxe_stream_take(&out, 16);
    if (id) __builtin_memcpy(id, reserved ? reserved : none, 16);
    for (u32 i = 0; i < n && !out.error; ++i) {
        u32 length = 0;
        while (names[i] && names[i][length]) ++length;
        wxe_stream_put(&out, length);
        uint8_t *p = length < WXE_RPC_MAX_BYTES ? wxe_stream_take(&out, 2 * length) : NULL;
        if (p) __builtin_memcpy(p, names[i], 2 * length);
        else out.error = NO_MEMORY;
        pad(&out, 2 * (length & 1));
    }
    u32 hr = wxe_proxy_transact(c, iid, NAMES, &out, &m, &in);
    if (hr) return hr;
    hr = wxe_stream_get(&in);
    for (u32 i = 0; i < n; ++i) ids[i] = (int32_t)wxe_stream_get(&in);
    wxe_proxy_end(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_invoke(void *c, const void *iid, int32_t member, const void *reserved, u32 lcid, u32 flags, void *params,
                        void *result, void *exception, u32 *bad) {
    static const uint8_t none[16];
    Arguments *a = params;
    Exception *e = exception;
    RPC_MESSAGE m;
    ProxyStream out = wxe_proxy_begin(), in;
    if (!a || (a->count && !a->args) || (a->names && !a->named)) out.error = BAD_POINTER;
    else if (a->count > MOST || a->names > a->count) out.error = INVALID;
    if (out.error) {
        wxe_rpc_free(out.data);
        return out.error;
    }
    wxe_stream_put(&out, (u32)member);
    wxe_stream_put(&out, lcid);
    wxe_stream_put(&out, flags);
    wxe_stream_put(&out, (result ? HAS_RESULT : 0) | (e ? HAS_EXCEPTION : 0) | (bad ? HAS_BAD : 0));
    uint8_t *id = wxe_stream_take(&out, 16);
    if (id) __builtin_memcpy(id, reserved ? reserved : none, 16);
    wxe_stream_put(&out, a->count);
    wxe_stream_put(&out, a->names);
    for (u32 i = 0; i < a->names; ++i) wxe_stream_put(&out, (u32)a->named[i]);
    for (u32 i = 0; i < a->count && !out.error; ++i) {
        Variant *v = &a->args[i], value;
        const int ref = v->type & VT_BYREF;
        wxe_stream_put(&out, ref ? v->type : 0);
        if (ref && !load(&value, v)) out.error = BAD_TYPE;
        else wxe_dispatch_put_value(&out, ref ? &value : v);
    }
    u32 hr = wxe_proxy_transact(c, iid, INVOKE, &out, &m, &in);
    if (hr) return hr;
    hr = wxe_stream_get(&in);
    const u32 wrong = wxe_stream_get(&in);
    if (bad && (hr == (u32)BAD_TYPE || hr == (u32)MISMATCH || hr == (u32)NOT_FOUND)) *bad = wrong; // of an argument
    if (result) {
        Variant v = {0};
        wxe_dispatch_get_value(&in, &v);
        *(Variant *)result = v; // the caller has initialized it
    }
    if (e) {
        Exception got = {0};
        const u32 codes = wxe_stream_get(&in);
        got.code = (u16)codes;
        got.help = wxe_stream_get(&in);
        got.error = wxe_stream_get(&in);
        for (u32 i = 0; i < 3; ++i) got.text[i] = wxe_dispatch_get_text(&in);
        if (hr == (u32)EXCEPTION && !in.error) *e = got;
        else for (u32 i = 0; i < 3; ++i) SysFreeString(got.text[i]);
    }
    for (u32 i = 0; i < a->count && !in.error; ++i) {
        if (!(a->args[i].type & VT_BYREF)) continue;
        Variant v = {0};
        wxe_dispatch_get_value(&in, &v);
        if (!in.error) store(&a->args[i], &v);
    }
    wxe_proxy_end(c, &m);
    return in.error ? in.error : hr;
}

// ---- Server
static void serve_info(Dispatch *d, ProxyStream *in, ProxyStream *out) {
    Object *info = NULL;
    const u32 i = wxe_stream_get(in), lcid = wxe_stream_get(in);
    if (in->error) return;
    u32 hr = d->vt->info(d, i, lcid, (void **)&info);
    uint8_t object[WXE_COM_REFERENCE];
    if (!(hr >> 31) && info) {
        u32 packed = wxe_com_pack(info, iid_type_info, object);
        if (packed) hr = packed;
    }
    wxe_stream_put(out, hr);
    if (!(hr >> 31)) {
        wxe_stream_put(out, info != NULL);
        uint8_t *p = info ? wxe_stream_take(out, sizeof object) : NULL;
        if (p) __builtin_memcpy(p, object, sizeof object);
    }
    if (info) info->vt->release(info);
}
static void serve_names(Dispatch *d, ProxyStream *in, ProxyStream *out) {
    const u32 n = wxe_stream_get(in), lcid = wxe_stream_get(in);
    uint8_t *id = wxe_stream_take(in, 16);
    if (!id || !n || n > MOST) {
        in->error = BAD_DATA;
        return;
    }
    // The texts get their terminators in memory of their own.
    u16 **names = wxe_rpc_alloc(n * (sizeof *names + sizeof(int32_t) + 4) + in->size);
    if (!names) {
        out->error = NO_MEMORY;
        return;
    }
    int32_t *ids = (int32_t *)(names + n);
    u16 *text = (u16 *)(ids + n);
    for (u32 i = 0; i < n; ++i) {
        const u32 length = wxe_stream_get(in);
        uint8_t *p = length < WXE_RPC_MAX_BYTES ? wxe_stream_take(in, 2 * length) : NULL;
        if (!p) {
            in->error = BAD_DATA;
            break;
        }
        wxe_stream_take(in, 2 * (length & 1));
        names[i] = text;
        ids[i] = -1;
        __builtin_memcpy(text, p, 2 * length);
        text[length] = 0;
        text += length + 1;
    }
    if (!in->error) {
        wxe_stream_put(out, d->vt->names(d, id, names, n, lcid, ids));
        for (u32 i = 0; i < n; ++i) wxe_stream_put(out, (u32)ids[i]);
    }
    wxe_rpc_free(names);
}
static void serve_invoke(Dispatch *d, ProxyStream *in, ProxyStream *out) {
    const int32_t member = (int32_t)wxe_stream_get(in);
    const u32 lcid = wxe_stream_get(in), flags = wxe_stream_get(in), wants = wxe_stream_get(in);
    uint8_t *id = wxe_stream_take(in, 16);
    const u32 count = wxe_stream_get(in), named = wxe_stream_get(in);
    if (in->error || count > MOST || named > count) {
        in->error = BAD_DATA;
        return;
    }
    // The arguments, the values that references name, and the named ids
    const u32 bytes = 2 * count * sizeof(Variant) + 4 * named;
    Variant *args = wxe_rpc_alloc(bytes + 1), *values = args + count;
    if (!args) {
        out->error = NO_MEMORY;
        return;
    }
    __builtin_memset(args, 0, bytes);
    int32_t *ids = (int32_t *)(values + count);
    for (u32 i = 0; i < named; ++i) ids[i] = (int32_t)wxe_stream_get(in);
    for (u32 i = 0; i < count && !in->error; ++i) {
        const u16 ref = (u16)wxe_stream_get(in);
        wxe_dispatch_get_value(in, &values[i]);
        if (in->error) break;
        if (!ref) {
            args[i] = values[i];
            continue;
        }
        if (ref != (VT_BYREF | VT_VARIANT) && ref != (VT_BYREF | values[i].type)) in->error = BAD_DATA;
        args[i].type = ref;
        args[i].object = ref == (VT_BYREF | VT_VARIANT) ? (void *)&values[i] : (void *)&values[i].bits;
    }
    if (!in->error) {
        Arguments a = {count ? args : NULL, named ? ids : NULL, count, named};
        Variant result = {0};
        Exception e = {0};
        u32 bad = 0;
        const u32 hr = d->vt->invoke(d, member, id, lcid, (u16)flags, &a, wants & HAS_RESULT ? &result : NULL,
                                     wants & HAS_EXCEPTION ? &e : NULL, wants & HAS_BAD ? &bad : NULL);
        if (e.fill) e.fill(&e);
        wxe_stream_put(out, hr);
        wxe_stream_put(out, bad);
        if (wants & HAS_RESULT) wxe_dispatch_put_value(out, &result);
        if (wants & HAS_EXCEPTION) {
            wxe_stream_put(out, e.code);
            wxe_stream_put(out, e.help);
            wxe_stream_put(out, e.error);
            for (u32 i = 0; i < 3; ++i) wxe_dispatch_put_text(out, e.text[i]);
        }
        for (u32 i = 0; i < count; ++i)
            if (args[i].type & VT_BYREF) wxe_dispatch_put_value(out, &values[i]);
        VariantClear(&result);
        for (u32 i = 0; i < 3; ++i) SysFreeString(e.text[i]);
    }
    for (u32 i = 0; i < count; ++i) VariantClear(&values[i]);
    wxe_rpc_free(args);
}
u32 wxe_dispatch_serve(void *server, void *channel, void *message, const void *iid) {
    RPC_MESSAGE *m = message;
    Dispatch *d = server;
    const u32 proc = m->ProcNum & 0x7fff;
    if (m->DataRepresentation != 0x10 || proc < COUNT || proc > INVOKE) return BAD_DATA;
    ProxyStream in = {m->Buffer, 0, m->BufferLength, 0}, out = wxe_proxy_begin();
    if (!out.error) {
        d->vt->base.add(d);
        if (proc == COUNT) {
            u32 n = 0;
            wxe_stream_put(&out, d->vt->count(d, &n));
            wxe_stream_put(&out, n);
        } else if (proc == INFO) serve_info(d, &in, &out);
        else if (proc == NAMES) serve_names(d, &in, &out);
        else serve_invoke(d, &in, &out);
        d->vt->base.release(d);
    }
    return wxe_proxy_answer(channel, m, iid, &in, &out);
}

// ---- The proxy
#define OVER_CHANNEL(p, call)                                                                                          \
    void *c = wxe_proxy_channel(p);                                                                                    \
    if (!c) return GONE;                                                                                               \
    u32 hr = call;                                                                                                     \
    wxe_proxy_channel_done(c);                                                                                         \
    return hr
static u32 API p_count(SystemProxy *p, u32 *n) { OVER_CHANNEL(p, wxe_dispatch_count(c, p->iid, n)); }
static u32 API p_info(SystemProxy *p, u32 i, u32 lcid, void **out) {
    OVER_CHANNEL(p, wxe_dispatch_info(c, p->iid, i, lcid, out));
}
static u32 API p_names(SystemProxy *p, const void *iid, u16 **names, u32 n, u32 lcid, int32_t *ids) {
    OVER_CHANNEL(p, wxe_dispatch_names(c, p->iid, iid, names, n, lcid, ids));
}
static u32 API p_invoke(SystemProxy *p, int32_t id, const void *iid, u32 lcid, u16 flags, Arguments *a, Variant *result,
                        Exception *e, u32 *bad) {
    OVER_CHANNEL(p, wxe_dispatch_invoke(c, p->iid, id, iid, lcid, flags, a, result, e, bad));
}
static const void *const proxy_methods[] = {wxe_proxy_query, wxe_proxy_add, wxe_proxy_release, p_count, p_info, p_names,
                                            p_invoke};
const SystemInterface wxe_dispatch_interface = {{0, 4, 2, [8] = 0xc0, [15] = 0x46}, WXE_DISPATCH_PROXY, proxy_methods,
                                                wxe_dispatch_serve};
