// SPDX-License-Identifier: MIT
// The common part of the proxies and stubs of Windows: see system_proxy.h.
#include "dispatcher.h"
#include "system_proxy.h"

#define API __stdcall
u32 wxe_com_pack(void *object, const void *iid, uint8_t *data);

enum {
    NO_MEMORY = 0x8007000eu, BAD_DATA = 0x800706f7u, BAD_POINTER = 0x80004003u, INVALID = 0x80070057u,
    NO_INTERFACE = 0x80004002u, GONE = 0x80010108u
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

static const uint8_t iid_unknown[16] = {[8] = 0xc0, [15] = 0x46};
static int same(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }

// ---- Messages
uint8_t *wxe_stream_take(ProxyStream *s, u32 n) {
    uint8_t *p = s->data + s->pos;
    if (s->error || n > s->size - s->pos) {
        if (!s->error) s->error = BAD_DATA;
        return NULL;
    }
    s->pos += n;
    return p;
}
void wxe_stream_put(ProxyStream *s, u32 v) {
    uint8_t *p = wxe_stream_take(s, 4);
    if (p) __builtin_memcpy(p, &v, 4);
}
u32 wxe_stream_get(ProxyStream *s) {
    u32 v = 0;
    uint8_t *p = wxe_stream_take(s, 4);
    if (p) __builtin_memcpy(&v, p, 4);
    return v;
}
u32 wxe_stream_put_object(ProxyStream *s, void *object, const void *iid) {
    uint8_t packed[WXE_COM_REFERENCE];
    u32 hr = wxe_com_pack(object, iid, packed);
    uint8_t *p = hr ? NULL : wxe_stream_take(s, sizeof packed);
    if (p) __builtin_memcpy(p, packed, sizeof packed);
    return hr ? hr : s->error;
}

ProxyStream wxe_proxy_begin(void) {
    ProxyStream s = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), 0, WXE_RPC_MAX_BYTES - 64, 0};
    if (!s.data) s.error = NO_MEMORY;
    return s;
}
u32 wxe_proxy_transact(void *channel, const void *iid, u32 method, ProxyStream *out, RPC_MESSAGE *m, ProxyStream *in) {
    Channel *c = channel;
    u32 status = 0, hr = out->error;
    *m = (RPC_MESSAGE){.DataRepresentation = 0x10, .ProcNum = method, .BufferLength = out->pos};
    if (!hr) hr = c->vt->get(c, m, iid);
    if (!(hr >> 31)) {
        __builtin_memcpy(m->Buffer, out->data, out->pos);
        hr = c->vt->send(c, m, &status);
        if (hr >> 31 && status) hr = status >> 31 ? status : 0x80070000u | (status & 0xffff);
    }
    wxe_rpc_free(out->data);
    if (hr >> 31) return hr;
    *in = (ProxyStream){m->Buffer, 0, m->BufferLength, 0};
    return 0;
}
void wxe_proxy_end(void *channel, RPC_MESSAGE *m) { ((Channel *)channel)->vt->drop(channel, m); }
u32 wxe_proxy_answer(void *channel, RPC_MESSAGE *m, const void *iid, const ProxyStream *in, ProxyStream *out) {
    Channel *c = channel;
    u32 hr = in->error ? in->error : out->error;
    if (!hr) {
        m->BufferLength = out->pos;
        hr = c->vt->get(c, m, iid);
        if (!(hr >> 31)) {
            __builtin_memcpy(m->Buffer, out->data, out->pos);
            hr = 0;
        }
    }
    wxe_rpc_free(out->data);
    return hr;
}

// ---- The proxy
u32 API wxe_proxy_query(SystemProxy *p, const void *iid, void **out) {
    return ((Object *)p->outer)->vt->query(p->outer, iid, out);
}
u32 API wxe_proxy_add(SystemProxy *p) { return ((Object *)p->outer)->vt->add(p->outer); }
u32 API wxe_proxy_release(SystemProxy *p) { return ((Object *)p->outer)->vt->release(p->outer); }
void *wxe_proxy_channel(SystemProxy *p) {
    Object *c = p->channel;
    if (c) c->vt->add(c);
    return c;
}
void wxe_proxy_channel_done(void *channel) { ((Object *)channel)->vt->release(channel); }

static const uint8_t iid_factory[16] = {0xd0, 0x69, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_proxy[16] = {0x34, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_stub[16] = {0xfc, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a};
static SystemProxy *of_buffer(void *b) { return (SystemProxy *)((uint8_t *)b - offsetof(SystemProxy, buffer)); }
static u32 API b_add(void *b) { return __atomic_add_fetch(&of_buffer(b)->refs, 1, __ATOMIC_RELAXED); }
static u32 API b_query(void *b, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = !iid ? NULL : same(iid, iid_unknown) || same(iid, iid_proxy) ? b : same(iid, of_buffer(b)->iid) ? of_buffer(b) : NULL;
    if (!*out) return NO_INTERFACE;
    ((Object *)*out)->vt->add(*out);
    return 0;
}
static void API b_disconnect(void *b) {
    Object *old = __atomic_exchange_n(&of_buffer(b)->channel, NULL, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
}
static u32 API b_release(void *b) {
    u32 refs = __atomic_sub_fetch(&of_buffer(b)->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        b_disconnect(b);
        wxe_rpc_free(of_buffer(b));
    }
    return refs;
}
static u32 API b_connect(void *b, Object *c) {
    if (!c) return INVALID;
    c->vt->add(c);
    Object *old = __atomic_exchange_n(&of_buffer(b)->channel, c, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
    return 0;
}
static const void *const buffer_methods[] = {b_query, b_add, b_release, b_connect, b_disconnect};

// ---- The stub
typedef struct { const void *vt; const SystemInterface *of; u32 refs; Object *server; uint8_t iid[16]; } Stub;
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
    return s->server ? s->of->serve(s->server, channel, m, s->iid) : GONE;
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

// ---- The factory
typedef struct { const void *vt; const SystemInterface *of; } Factory; // `of` is NULL for type libraries
static const SystemInterface *interface_of(const Factory *f, const void *iid) {
#ifndef _M_IX86
    if (!f->of) return wxe_typelib_interface(iid);
#endif
    (void)iid;
    return f->of;
}
static u32 API f_query(Factory *f, const void *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = iid && (same(iid, iid_unknown) || same(iid, iid_factory)) ? f : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 API f_refs(Factory *f) { (void)f; return 1; }
static u32 API f_proxy(Factory *f, Object *outer, const void *iid, void **buffer, void **out) {
    if (buffer) *buffer = NULL;
    if (out) *out = NULL;
    if (!buffer || !out || !iid) return INVALID;
    const SystemInterface *of = interface_of(f, iid);
    if (!of) return NO_INTERFACE;
    SystemProxy *p = wxe_rpc_alloc(sizeof *p);
    if (!p) return NO_MEMORY;
    *p = (SystemProxy){of->methods, buffer_methods, 1, outer, NULL, {0}};
    __builtin_memcpy(p->iid, iid, 16);
    if (!outer) p->outer = &p->buffer;
    wxe_proxy_add(p); // the reference of *out
    *buffer = &p->buffer;
    *out = p;
    return 0;
}
static u32 API f_stub(Factory *f, const void *iid, Object *server, void **out) {
    if (!out || !iid) return INVALID;
    *out = NULL;
    const SystemInterface *of = interface_of(f, iid);
    if (!of) return NO_INTERFACE;
    Stub *s = wxe_rpc_alloc(sizeof *s);
    if (!s) return NO_MEMORY;
    *s = (Stub){stub_methods, of, 1, NULL, {0}};
    __builtin_memcpy(s->iid, iid, 16);
    u32 hr = server ? s_connect(s, server) : 0;
    if (hr) s_release(s);
    else *out = s;
    return hr;
}
static const void *const factory_methods[] = {f_query, f_refs, f_refs, f_proxy, f_stub};
static const Factory factories[] = {{factory_methods, &wxe_dispatch_interface},
                                    {factory_methods, &wxe_service_provider_interface},
                                    {factory_methods, &wxe_persist_interface}};
enum { FACTORIES = sizeof factories / sizeof *factories };
int wxe_system_proxy_class(const void *iid, void *class) {
    for (u32 i = 0; i < FACTORIES; ++i)
        if (same(iid, factories[i].of->iid)) {
            __builtin_memcpy(class, factories[i].of->class, 16);
            return 1;
        }
    return 0;
}
void *wxe_system_proxy_factory(const void *class) {
    for (u32 i = 0; i < FACTORIES; ++i)
        if (same(class, factories[i].of->class)) return (void *)&factories[i];
#ifndef _M_IX86
    static const uint8_t automation[16] = {0x24, 4, 2, [8] = 0xc0, [15] = 0x46}; // PSOAInterface
    static const Factory libraries = {factory_methods, NULL};
    if (same(class, automation)) return (void *)&libraries;
#endif
    return NULL;
}
