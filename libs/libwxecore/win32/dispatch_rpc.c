// SPDX-License-Identifier: MIT
// IDispatch between processes: see dispatch_rpc.h. Both sides are this file,
// so the messages have a form of their own around the VARIANTs.
#include "dispatcher.h"
#include "automation.h"
#include "rpc.h"
#include "user_marshal.h"
#include "dispatch_rpc.h"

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
typedef struct {
    Methods base;
    u32 (API *get)(void *, RPC_MESSAGE *, const void *);
    u32 (API *send)(void *, RPC_MESSAGE *, u32 *);
    u32 (API *drop)(void *, RPC_MESSAGE *);
} ChannelMethods;
typedef struct { const ChannelMethods *vt; } Channel;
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

static const uint8_t iid_unknown[16] = {[8] = 0xc0, [15] = 0x46},
                     iid_type_info[16] = {1, 4, 2, [8] = 0xc0, [15] = 0x46};
static int same(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }

// ---- Messages
typedef struct { uint8_t *data; u32 pos, size, error; } Stream;
static uint8_t *take(Stream *s, u32 n) {
    uint8_t *p = s->data + s->pos;
    if (s->error || n > s->size - s->pos) {
        if (!s->error) s->error = BAD_DATA;
        return NULL;
    }
    s->pos += n;
    return p;
}
static void put(Stream *s, u32 v) {
    uint8_t *p = take(s, 4);
    if (p) __builtin_memcpy(p, &v, 4);
}
static u32 get(Stream *s) {
    u32 v = 0;
    uint8_t *p = take(s, 4);
    if (p) __builtin_memcpy(&v, p, 4);
    return v;
}
static void align(Stream *s) { take(s, -s->pos & 7); }
static void pad(Stream *s, u32 n) {
    uint8_t *p = take(s, n);
    if (p) __builtin_memset(p, 0, n);
}
static void put_value(Stream *s, Variant *v) {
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
static void get_value(Stream *s, Variant *v) {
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
static void put_text(Stream *s, u16 *text) {
    Variant v = {.type = text ? VT_BSTR : VT_EMPTY};
    if (text) v.string = text;
    put_value(s, &v);
}
static u16 *get_text(Stream *s) {
    Variant v = {0};
    get_value(s, &v);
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
// Sends what `out` holds. The caller frees the answer.
static u32 transact(Channel *channel, const void *iid, u32 proc, Stream *out, RPC_MESSAGE *m, Stream *in) {
    u32 status = 0, hr = out->error;
    *m = (RPC_MESSAGE){.DataRepresentation = 0x10, .ProcNum = proc, .BufferLength = out->pos};
    if (!hr) hr = channel->vt->get(channel, m, iid);
    if (!(hr >> 31)) {
        __builtin_memcpy(m->Buffer, out->data, out->pos);
        hr = channel->vt->send(channel, m, &status);
        if (hr >> 31 && status) hr = status >> 31 ? status : 0x80070000u | (status & 0xffff);
    }
    wxe_rpc_free(out->data);
    if (hr >> 31) return hr;
    *in = (Stream){m->Buffer, 0, m->BufferLength, 0};
    return 0;
}
static Stream begin(void) {
    Stream s = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), 0, WXE_RPC_MAX_BYTES - 64, 0};
    if (!s.data) s.error = NO_MEMORY;
    return s;
}
u32 wxe_dispatch_count(void *c, const void *iid, u32 *n) {
    RPC_MESSAGE m;
    Stream out = begin(), in;
    if (!n) out.error = BAD_POINTER;
    u32 hr = transact(c, iid, COUNT, &out, &m, &in);
    if (n) *n = 0;
    if (hr) return hr;
    hr = get(&in);
    *n = get(&in);
    ((Channel *)c)->vt->drop(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_info(void *c, const void *iid, u32 i, u32 lcid, void **info) {
    RPC_MESSAGE m;
    Stream out = begin(), in;
    if (!info) out.error = BAD_POINTER;
    else *info = NULL;
    put(&out, i);
    put(&out, lcid);
    u32 hr = transact(c, iid, INFO, &out, &m, &in);
    if (hr) return hr;
    hr = get(&in);
    if (!(hr >> 31) && get(&in)) {
        uint8_t *p = take(&in, WXE_COM_REFERENCE);
        if (p) in.error = wxe_com_unpack(p, info);
    }
    ((Channel *)c)->vt->drop(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_names(void *c, const void *iid, const void *reserved, u16 **names, u32 n, u32 lcid, int32_t *ids) {
    static const uint8_t none[16];
    RPC_MESSAGE m;
    Stream out = begin(), in;
    if (!names || !ids) out.error = BAD_POINTER;
    else if (!n || n > MOST) out.error = INVALID;
    put(&out, n);
    put(&out, lcid);
    uint8_t *id = take(&out, 16);
    if (id) __builtin_memcpy(id, reserved ? reserved : none, 16);
    for (u32 i = 0; i < n && !out.error; ++i) {
        u32 length = 0;
        while (names[i] && names[i][length]) ++length;
        put(&out, length);
        uint8_t *p = length < WXE_RPC_MAX_BYTES ? take(&out, 2 * length) : NULL;
        if (p) __builtin_memcpy(p, names[i], 2 * length);
        else out.error = NO_MEMORY;
        pad(&out, 2 * (length & 1));
    }
    u32 hr = transact(c, iid, NAMES, &out, &m, &in);
    if (hr) return hr;
    hr = get(&in);
    for (u32 i = 0; i < n; ++i) ids[i] = (int32_t)get(&in);
    ((Channel *)c)->vt->drop(c, &m);
    return in.error ? in.error : hr;
}
u32 wxe_dispatch_invoke(void *c, const void *iid, int32_t member, const void *reserved, u32 lcid, u32 flags, void *params,
                        void *result, void *exception, u32 *bad) {
    static const uint8_t none[16];
    Arguments *a = params;
    Exception *e = exception;
    RPC_MESSAGE m;
    Stream out = begin(), in;
    if (!a || (a->count && !a->args) || (a->names && !a->named)) out.error = BAD_POINTER;
    else if (a->count > MOST || a->names > a->count) out.error = INVALID;
    if (out.error) {
        wxe_rpc_free(out.data);
        return out.error;
    }
    put(&out, (u32)member);
    put(&out, lcid);
    put(&out, flags);
    put(&out, (result ? HAS_RESULT : 0) | (e ? HAS_EXCEPTION : 0) | (bad ? HAS_BAD : 0));
    uint8_t *id = take(&out, 16);
    if (id) __builtin_memcpy(id, reserved ? reserved : none, 16);
    put(&out, a->count);
    put(&out, a->names);
    for (u32 i = 0; i < a->names; ++i) put(&out, (u32)a->named[i]);
    for (u32 i = 0; i < a->count && !out.error; ++i) {
        Variant *v = &a->args[i], value;
        const int ref = v->type & VT_BYREF;
        put(&out, ref ? v->type : 0);
        if (ref && !load(&value, v)) out.error = BAD_TYPE;
        else put_value(&out, ref ? &value : v);
    }
    u32 hr = transact(c, iid, INVOKE, &out, &m, &in);
    if (hr) return hr;
    hr = get(&in);
    const u32 wrong = get(&in);
    if (bad && (hr == (u32)BAD_TYPE || hr == (u32)MISMATCH || hr == (u32)NOT_FOUND)) *bad = wrong; // of an argument
    if (result) {
        Variant v = {0};
        get_value(&in, &v);
        *(Variant *)result = v; // the caller has initialized it
    }
    if (e) {
        Exception got = {0};
        const u32 codes = get(&in);
        got.code = (u16)codes;
        got.help = get(&in);
        got.error = get(&in);
        for (u32 i = 0; i < 3; ++i) got.text[i] = get_text(&in);
        if (hr == (u32)EXCEPTION && !in.error) *e = got;
        else for (u32 i = 0; i < 3; ++i) SysFreeString(got.text[i]);
    }
    for (u32 i = 0; i < a->count && !in.error; ++i) {
        if (!(a->args[i].type & VT_BYREF)) continue;
        Variant v = {0};
        get_value(&in, &v);
        if (!in.error) store(&a->args[i], &v);
    }
    ((Channel *)c)->vt->drop(c, &m);
    return in.error ? in.error : hr;
}

// ---- Server
static void serve_info(Dispatch *d, Stream *in, Stream *out) {
    Object *info = NULL;
    const u32 i = get(in), lcid = get(in);
    if (in->error) return;
    u32 hr = d->vt->info(d, i, lcid, (void **)&info);
    uint8_t object[WXE_COM_REFERENCE];
    if (!(hr >> 31) && info) {
        u32 packed = wxe_com_pack(info, iid_type_info, object);
        if (packed) hr = packed;
    }
    put(out, hr);
    if (!(hr >> 31)) {
        put(out, info != NULL);
        uint8_t *p = info ? take(out, sizeof object) : NULL;
        if (p) __builtin_memcpy(p, object, sizeof object);
    }
    if (info) info->vt->release(info);
}
static void serve_names(Dispatch *d, Stream *in, Stream *out) {
    const u32 n = get(in), lcid = get(in);
    uint8_t *id = take(in, 16);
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
        const u32 length = get(in);
        uint8_t *p = length < WXE_RPC_MAX_BYTES ? take(in, 2 * length) : NULL;
        if (!p) {
            in->error = BAD_DATA;
            break;
        }
        take(in, 2 * (length & 1));
        names[i] = text;
        ids[i] = -1;
        __builtin_memcpy(text, p, 2 * length);
        text[length] = 0;
        text += length + 1;
    }
    if (!in->error) {
        put(out, d->vt->names(d, id, names, n, lcid, ids));
        for (u32 i = 0; i < n; ++i) put(out, (u32)ids[i]);
    }
    wxe_rpc_free(names);
}
static void serve_invoke(Dispatch *d, Stream *in, Stream *out) {
    const int32_t member = (int32_t)get(in);
    const u32 lcid = get(in), flags = get(in), wants = get(in);
    uint8_t *id = take(in, 16);
    const u32 count = get(in), named = get(in);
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
    for (u32 i = 0; i < named; ++i) ids[i] = (int32_t)get(in);
    for (u32 i = 0; i < count && !in->error; ++i) {
        const u16 ref = (u16)get(in);
        get_value(in, &values[i]);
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
        put(out, hr);
        put(out, bad);
        if (wants & HAS_RESULT) put_value(out, &result);
        if (wants & HAS_EXCEPTION) {
            put(out, e.code);
            put(out, e.help);
            put(out, e.error);
            for (u32 i = 0; i < 3; ++i) put_text(out, e.text[i]);
        }
        for (u32 i = 0; i < count; ++i)
            if (args[i].type & VT_BYREF) put_value(out, &values[i]);
        VariantClear(&result);
        for (u32 i = 0; i < 3; ++i) SysFreeString(e.text[i]);
    }
    for (u32 i = 0; i < count; ++i) VariantClear(&values[i]);
    wxe_rpc_free(args);
}
u32 wxe_dispatch_serve(void *server, void *channel, void *message, const void *iid) {
    RPC_MESSAGE *m = message;
    Channel *c = channel;
    Dispatch *d = server;
    const u32 proc = m->ProcNum & 0x7fff;
    if (m->DataRepresentation != 0x10 || proc < COUNT || proc > INVOKE) return BAD_DATA;
    Stream in = {m->Buffer, 0, m->BufferLength, 0}, out = begin();
    if (!out.error) {
        d->vt->base.add(d);
        if (proc == COUNT) {
            u32 n = 0;
            put(&out, d->vt->count(d, &n));
            put(&out, n);
        } else if (proc == INFO) serve_info(d, &in, &out);
        else if (proc == NAMES) serve_names(d, &in, &out);
        else serve_invoke(d, &in, &out);
        d->vt->base.release(d);
    }
    u32 hr = in.error ? in.error : out.error;
    if (!hr) {
        m->BufferLength = out.pos;
        hr = c->vt->get(c, m, iid);
        if (!(hr >> 31)) {
            __builtin_memcpy(m->Buffer, out.data, out.pos);
            hr = 0;
        }
    }
    wxe_rpc_free(out.data);
    return hr;
}

// ---- The proxy and the stub as objects
typedef struct {
    const DispatchMethods *vt;
    const void *buffer; // IRpcProxyBuffer
    u32 refs;
    Object *outer;
    Channel *channel;
    uint8_t iid[16];
} Proxy;
static u32 API p_query(Proxy *p, const void *iid, void **out) { return p->outer->vt->query(p->outer, iid, out); }
static u32 API p_add(Proxy *p) { return p->outer->vt->add(p->outer); }
static u32 API p_release(Proxy *p) { return p->outer->vt->release(p->outer); }
#define OVER_CHANNEL(p, call)                                                                                          \
    Channel *c = (p)->channel;                                                                                         \
    if (!c) return GONE;                                                                                               \
    c->vt->base.add(c); /* a reentrant Disconnect may drop it */                                                       \
    u32 hr = call;                                                                                                     \
    c->vt->base.release(c);                                                                                            \
    return hr
static u32 API p_count(Proxy *p, u32 *n) { OVER_CHANNEL(p, wxe_dispatch_count(c, p->iid, n)); }
static u32 API p_info(Proxy *p, u32 i, u32 lcid, void **out) {
    OVER_CHANNEL(p, wxe_dispatch_info(c, p->iid, i, lcid, out));
}
static u32 API p_names(Proxy *p, const void *iid, u16 **names, u32 n, u32 lcid, int32_t *ids) {
    OVER_CHANNEL(p, wxe_dispatch_names(c, p->iid, iid, names, n, lcid, ids));
}
static u32 API p_invoke(Proxy *p, int32_t id, const void *iid, u32 lcid, u16 flags, Arguments *a, Variant *result,
                        Exception *e, u32 *bad) {
    OVER_CHANNEL(p, wxe_dispatch_invoke(c, p->iid, id, iid, lcid, flags, a, result, e, bad));
}
static const void *const proxy_methods[] = {p_query, p_add, p_release, p_count, p_info, p_names, p_invoke};

static const uint8_t iid_factory[16] = {0xd0, 0x69, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_proxy[16] = {0x34, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_stub[16] = {0xfc, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a};
static Proxy *of_buffer(void *b) { return (Proxy *)((uint8_t *)b - offsetof(Proxy, buffer)); }
static u32 API b_add(void *b) { return __atomic_add_fetch(&of_buffer(b)->refs, 1, __ATOMIC_RELAXED); }
static u32 API b_query(void *b, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = !iid ? NULL : same(iid, iid_unknown) || same(iid, iid_proxy) ? b : same(iid, of_buffer(b)->iid) ? of_buffer(b) : NULL;
    if (!*out) return NO_INTERFACE;
    ((Object *)*out)->vt->add(*out);
    return 0;
}
static void API b_disconnect(void *b) {
    Channel *old = __atomic_exchange_n(&of_buffer(b)->channel, NULL, __ATOMIC_ACQ_REL);
    if (old) old->vt->base.release(old);
}
static u32 API b_release(void *b) {
    u32 refs = __atomic_sub_fetch(&of_buffer(b)->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        b_disconnect(b);
        wxe_rpc_free(of_buffer(b));
    }
    return refs;
}
static u32 API b_connect(void *b, Channel *c) {
    if (!c) return INVALID;
    c->vt->base.add(c);
    Channel *old = __atomic_exchange_n(&of_buffer(b)->channel, c, __ATOMIC_ACQ_REL);
    if (old) old->vt->base.release(old);
    return 0;
}
static const void *const buffer_methods[] = {b_query, b_add, b_release, b_connect, b_disconnect};

typedef struct { const void *vt; u32 refs; Object *server; uint8_t iid[16]; } Stub;
static u32 API s_query(Stub *s, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = iid && (same(iid, iid_unknown) || same(iid, iid_stub)) ? s : NULL;
    if (!*out) return NO_INTERFACE;
    __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED);
    return 0;
}
static u32 API s_add(Stub *s) { return __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED); }
static void API s_disconnect(Stub *s) {
    Object *old = __atomic_exchange_n(&s->server, NULL, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
}
static u32 API s_release(Stub *s) {
    u32 refs = __atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        s_disconnect(s);
        wxe_rpc_free(s);
    }
    return refs;
}
static u32 API s_connect(Stub *s, Object *server) {
    void *found = NULL;
    if (!server) return INVALID;
    u32 hr = server->vt->query(server, s->iid, &found);
    if (hr >> 31) return hr;
    Object *old = __atomic_exchange_n(&s->server, found, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
    return 0;
}
static u32 API s_invoke(Stub *s, void *m, void *channel) {
    if (!m || !channel) return INVALID;
    return s->server ? wxe_dispatch_serve(s->server, channel, m, s->iid) : GONE;
}
static void *API s_supports(Stub *s, const void *iid) { return iid && same(iid, s->iid) ? (s_add(s), s) : NULL; }
static u32 API s_count(Stub *s) { return s->server != NULL; }
static u32 API s_lend(Stub *s, void **out) {
    if (!out) return BAD_POINTER;
    *out = s->server;
    return *out ? 0 : 0x8000ffffu;
}
static void API s_return(Stub *s, void *object) { (void)s, (void)object; }
static const void *const stub_methods[] = {s_query, s_add, s_release, s_connect, s_disconnect, s_invoke, s_supports, s_count,
                                           s_lend, s_return};

static u32 API f_query(Object *f, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = iid && (same(iid, iid_unknown) || same(iid, iid_factory)) ? f : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 API f_refs(Object *f) { (void)f; return 1; }
static u32 API f_proxy(Object *f, Object *outer, const void *iid, void **buffer, void **out) {
    (void)f;
    if (buffer) *buffer = NULL;
    if (out) *out = NULL;
    if (!buffer || !out || !iid) return INVALID;
    Proxy *p = wxe_rpc_alloc(sizeof *p);
    if (!p) return NO_MEMORY;
    *p = (Proxy){(const void *)proxy_methods, buffer_methods, 1, outer, NULL, {0}};
    __builtin_memcpy(p->iid, iid, 16);
    if (!outer) p->outer = (Object *)&p->buffer;
    p_add(p); // the reference of *out
    *buffer = &p->buffer;
    *out = p;
    return 0;
}
static u32 API f_stub(Object *f, const void *iid, Object *server, void **out) {
    (void)f;
    if (!out || !iid) return INVALID;
    *out = NULL;
    Stub *s = wxe_rpc_alloc(sizeof *s);
    if (!s) return NO_MEMORY;
    *s = (Stub){stub_methods, 1, NULL, {0}};
    __builtin_memcpy(s->iid, iid, 16);
    u32 hr = server ? s_connect(s, server) : 0;
    if (hr) s_release(s);
    else *out = s;
    return hr;
}
void *wxe_dispatch_factory(void) {
    static const void *const methods[] = {f_query, f_refs, f_refs, f_proxy, f_stub};
    static const void *const factory = methods;
    return (void *)&factory;
}
