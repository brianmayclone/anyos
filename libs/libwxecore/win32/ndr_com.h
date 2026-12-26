// SPDX-License-Identifier: MIT
// COM proxies and stubs of MIDL's tables, on top of the interpreter of ndr.c.
// A proxy turns a method into a message for its IRpcChannelBuffer. A stub
// turns the message into a call of the server's object.
#pragma once

enum { NO_INTERFACE_HR = 0x80004002u, POINTER_HR = 0x80004003u, DISCONNECTED = 0x80010108u, MEMORY_HR = 0x8007000eu,
       NOT_IMPL_HR = 0x80004001u, STUBLESS_LIMIT = 512 };

typedef struct Unknown { const struct UnknownMethods *vt; } Unknown;
typedef struct UnknownMethods {
    uint32_t (__stdcall *query)(void *, const void *, void **);
    uint32_t (__stdcall *add)(void *);
    uint32_t (__stdcall *release)(void *);
} UnknownMethods;
typedef struct {
    UnknownMethods base;
    uint32_t (__stdcall *get)(void *, RPC_MESSAGE *, const void *iid);
    uint32_t (__stdcall *send)(void *, RPC_MESSAGE *, uint32_t *status);
    uint32_t (__stdcall *drop)(void *, RPC_MESSAGE *);
    uint32_t (__stdcall *context)(void *, uint32_t *, void **);
    uint32_t (__stdcall *connected)(void *);
} ChannelMethods; // IRpcChannelBuffer
typedef struct { const ChannelMethods *vt; } Channel;

typedef struct { const uint8_t *iid; const Interpreter *info; uint32_t methods; const Word *dispatch; } StubHeader;
typedef struct { const Stub *stub; const uint8_t *procedures; const uint16_t *offsets; } ProxyInfo;
typedef struct {
    const void *const *proxies;
    const StubHeader *const *stubs;
    const char *const *names;
    const Word *delegated;
    const void *find;
    uint16_t count, version;
} ProxyFile;
typedef struct Factory { const void *vt; int32_t refs; const ProxyFile *const *files; int32_t filler; } Factory;

typedef struct {
    const Word *vt;         // the interface that the client calls
    const void *buffer;     // IRpcProxyBuffer
    uint32_t refs;
    Unknown *outer;
    Channel *channel;
    const ProxyInfo *info;
    const uint8_t *iid;
    Factory *factory;
    Word table[];
} Proxy;
typedef struct {
    const Word *vt;         // CStdStubBuffer, whose fields programs may read
    int32_t refs;
    Unknown *server;
    const void *call_factory;
    const void *async;
    Factory *factory;
    const void *manager;
    StubHeader header;      // directly before its table, as in MIDL's data
    Word table[10];
} ComStub;
_Static_assert(offsetof(ComStub, table) == offsetof(ComStub, header) + sizeof(StubHeader), "stub header");

static const uint8_t iid_unknown[16] = {[8] = 0xc0, [15] = 0x46};
static const uint8_t iid_factory[16] = {0xd0, 0x69, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_proxy_buffer[16] = {0x34, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a},
                     iid_stub_buffer[16] = {0xfc, 0x6a, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a};
static int same_id(const void *a, const void *b) {
    const uint8_t *x = a, *y = b;
    for (unsigned i = 0; i < 16; ++i)
        if (x[i] != y[i]) return 0;
    return 1;
}
static uint32_t failure(uint32_t error) { return !error || error >> 31 ? error : 0x80070000u | (error & 0xffff); }
static void *lookup_id(const Factory *f, const uint8_t *iid, const ProxyFile **file, unsigned *at) {
    for (const ProxyFile *const *list = f->files; list && *list; ++list)
        for (unsigned i = 0; i < (*list)->count; ++i)
            if ((*list)->stubs[i] && same_id((*list)->stubs[i]->iid, iid)) {
                *file = *list;
                *at = i;
                return (void *)(*list)->stubs[i];
            }
    return NULL;
}

// What a failed call leaves in the caller's outputs: nothing to free.
static void clear_outputs(Frame *f) {
    for (unsigned i = 0; i < f->count; ++i) {
        const Param *p = &f->params[i];
        const uint8_t *t = p->type;
        uint8_t *to = (uint8_t *)f->args[p->slot];
        if ((p->flags & (IN | OUT | RETVAL)) != OUT || !to) continue;
        if (in_slot(p)) t = pointee(t);
        unsigned n = is_string(t[0]) || conformant(t) ? 0 : memory_size(&f->ndr, t);
        while (n) to[--n] = 0;
    }
}

void wxe_com_call_failed(const void *iid, uint32_t method, uint32_t hr); // com_log.h
void wxe_com_call_done(const void *iid, uint32_t method, uint32_t hr, const char *shape);
#ifdef _M_IX86
static void call_done(const Proxy *p, const Frame *f, uint32_t hr) { (void)p, (void)f, (void)hr; }
#else
#include "error_report.h"
// Names each parameter: i or o, then two digits for its type and for what a
// pointer leads to, and - for an output without an object.
static void call_done(const Proxy *proxy, const Frame *f, uint32_t hr) {
    static const char digits[] = "0123456789abcdef";
    char text[80] = "with", *at = text + 4;
    if (!wxe_error_report()) return;
    for (unsigned i = 0; i < f->count && at < text + 70; ++i) {
        const Param *p = &f->params[i];
        const uint8_t *t = p->type;
        *at++ = ' ';
        if (p->flags & IN) *at++ = 'i';
        if (p->flags & (OUT | RETVAL)) *at++ = 'o';
        *at++ = digits[*t >> 4], *at++ = digits[*t & 15];
        if (*t >= T_RP && *t <= T_FP) t = pointee(t), *at++ = digits[*t >> 4], *at++ = digits[*t & 15];
        if ((p->flags & (IN | OUT | RETVAL)) == OUT && (*t == T_IP || *t == T_UP || *t == T_OP) && f->args[p->slot] &&
            !*(const Word *)f->args[p->slot])
            *at++ = '-';
    }
    wxe_com_call_done(proxy->iid, f->proc, hr, text);
}
#endif

// One method call of a proxy. Its frame holds the interface pointer first.
static uint32_t com_exchange(Frame *f) {
    Proxy *proxy = (Proxy *)f->args[0];
    Word given[MAX_WORDS];
    bytes(given, f->args, sizeof given);
    for (unsigned i = 0; i < f->count; ++i) {
        const Param *p = &f->params[i];
        if (((p->flags & SIMPLE_REF) || (!(p->flags & BASE) && p->type[0] == T_RP)) && !f->args[p->slot])
            return failure(NULL_REFERENCE);
    }
    Channel *channel = proxy->channel;
    if (!channel) {
        clear_outputs(f);
        return DISCONNECTED;
    }
    channel->vt->base.add(channel); // a reentrant Disconnect may drop it
    Stream request = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), WXE_RPC_MAX_BYTES, 0};
    RPC_MESSAGE m = {.DataRepresentation = 0x10, .ProcNum = f->proc};
    uint32_t status = 0, hr = request.data ? failure(encode(f, &request, IN, WRITE)) : MEMORY_HR;
    if (!hr) {
        m.BufferLength = request.pos;
        hr = channel->vt->get(channel, &m, proxy->iid);
    }
    int sent = !(hr >> 31);
    if (sent) {
        bytes(m.Buffer, request.data, request.pos);
        hr = channel->vt->send(channel, &m, &status);
        if (!(hr >> 31)) hr = 0;
        else if (status) hr = failure(status);
    }
    wxe_rpc_free(request.data);
    if (sent && !hr) {
        Stream reply = {m.Buffer, m.BufferLength, 0};
        hr = m.DataRepresentation == 0x10 ? failure(decode(f, &reply, OUT)) : failure(BAD_STUB);
        discard(&f->ndr, hr != 0);
        channel->vt->drop(channel, &m);
    }
    channel->vt->base.release(channel);
    uint32_t result = hr ? hr : (uint32_t)f->args[f->words - 1];
    if (result >> 31) wxe_com_call_failed(proxy->iid, f->proc, result);
    else call_done(proxy, f, result);
    if (!hr) return result;
    bytes(f->args, given, sizeof given);
    clear_outputs(f);
    return hr;
}

// Called by the entries of proxy64.asm and proxy32.asm.
uint32_t __stdcall wxe_ndr_stubless(const Word *args, uint32_t method, void *extra) {
    Proxy *proxy = (Proxy *)args[0];
    const uint8_t *format = proxy->info->procedures + proxy->info->offsets[method];
    Frame f;
#ifdef _M_IX86
    *(uint32_t *)extra = word16(format + 8) - sizeof(Word); // without the result
#endif
    unsigned error = describe(&f, proxy->info->stub, format);
    if (!error && (!f.object || f.proc != method)) error = BAD_STUB;
    if (error) {
        wxe_com_call_failed(proxy->iid, method, failure(error));
        return failure(error);
    }
    bytes(f.args, args, sizeof(Word) * (f.words - 1));
    f.args[f.words - 1] = 0;
#ifndef _M_IX86
    for (unsigned i = 0; i < f.count; ++i) {
        const Param *p = &f.params[i];
        if (p->slot < 4 && (p->flags & BASE) && !(p->flags & SIMPLE_REF) &&
            (*p->type == T_FLOAT || *p->type == T_DOUBLE))
            f.args[p->slot] = ((const Word *)extra)[p->slot];
    }
#endif
    return com_exchange(&f);
}
extern const uint8_t wxe_ndr_thunks[];

uint32_t WIN(IUnknown_QueryInterface_Proxy, 12) IUnknown_QueryInterface_Proxy(void *object, const void *iid, void **out);
uint32_t WIN(IUnknown_AddRef_Proxy, 4) IUnknown_AddRef_Proxy(void *object);
uint32_t WIN(IUnknown_Release_Proxy, 4) IUnknown_Release_Proxy(void *object);
// Programs can also pass an object that is no proxy.
static Unknown *identity(void *object) {
    Proxy *p = object;
    return p->vt[1] == (Word)IUnknown_AddRef_Proxy ? p->outer : object;
}
uint32_t IUnknown_QueryInterface_Proxy(void *object, const void *iid, void **out) {
    Unknown *o = identity(object);
    return o->vt->query(o, iid, out);
}
uint32_t IUnknown_AddRef_Proxy(void *object) {
    Unknown *o = identity(object);
    return o->vt->add(o);
}
uint32_t IUnknown_Release_Proxy(void *object) {
    Unknown *o = identity(object);
    return o->vt->release(o);
}

static uint32_t __stdcall factory_query(Factory *f, const void *iid, void **out) {
    if (!out) return POINTER_HR;
    *out = NULL;
    if (!iid || (!same_id(iid, iid_unknown) && !same_id(iid, iid_factory))) return NO_INTERFACE_HR;
    __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
    *out = f;
    return 0;
}
static uint32_t __stdcall factory_add(Factory *f) {
    return (uint32_t)__atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t __stdcall factory_release(Factory *f) { // static data of the proxy DLL
    return (uint32_t)__atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
}

static Proxy *of_buffer(void *buffer) { return (Proxy *)((uint8_t *)buffer - offsetof(Proxy, buffer)); }
static uint32_t __stdcall buffer_add(void *b) {
    return __atomic_add_fetch(&of_buffer(b)->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t __stdcall buffer_query(void *b, const void *iid, void **out) {
    if (!out) return POINTER_HR;
    *out = NULL;
    Proxy *p = of_buffer(b);
    if (!iid) return NO_INTERFACE_HR;
    if (same_id(iid, iid_unknown) || same_id(iid, iid_proxy_buffer)) *out = b;
    else if (same_id(iid, p->iid)) *out = p;
    else return NO_INTERFACE_HR;
    ((Unknown *)*out)->vt->add(*out);
    return 0;
}
static void __stdcall buffer_disconnect(void *b) {
    Channel *old = __atomic_exchange_n(&of_buffer(b)->channel, NULL, __ATOMIC_ACQ_REL);
    if (old) old->vt->base.release(old);
}
static uint32_t __stdcall buffer_connect(void *b, Channel *channel) {
    if (!channel) return 0x80070057u;
    channel->vt->base.add(channel);
    Channel *old = __atomic_exchange_n(&of_buffer(b)->channel, channel, __ATOMIC_ACQ_REL);
    if (old) old->vt->base.release(old);
    return 0;
}
static uint32_t __stdcall buffer_release(void *b) {
    Proxy *p = of_buffer(b);
    uint32_t refs = __atomic_sub_fetch(&p->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        Factory *f = p->factory;
        buffer_disconnect(b);
        wxe_rpc_free(p);
        factory_release(f);
    }
    return refs;
}

// Interfaces derived from IDispatch leave its four methods to the proxy of
// IDispatch. Their messages keep the derived interface's own IID.
#include "dispatch_rpc.h"
static const uint8_t iid_dispatch[16] = {0, 4, 2, [8] = 0xc0, [15] = 0x46};
static int foreign_base(const ProxyFile *file, unsigned at) {
    const uint8_t *base = file->delegated ? (const uint8_t *)file->delegated[at] : NULL;
    return !base ? 0 : same_id(base, iid_dispatch) ? 7 : -1;
}
#define OVER_CHANNEL(call)                                                                                             \
    Channel *c = p->channel;                                                                                           \
    if (!c) return DISCONNECTED;                                                                                       \
    c->vt->base.add(c);                                                                                                \
    uint32_t hr = call;                                                                                                \
    c->vt->base.release(c);                                                                                            \
    return hr
static uint32_t __stdcall base_count(Proxy *p, uint32_t *n) { OVER_CHANNEL(wxe_dispatch_count(c, p->iid, n)); }
static uint32_t __stdcall base_info(Proxy *p, uint32_t i, uint32_t lcid, void **out) {
    OVER_CHANNEL(wxe_dispatch_info(c, p->iid, i, lcid, out));
}
static uint32_t __stdcall base_names(Proxy *p, const void *iid, uint16_t **names, uint32_t n, uint32_t lcid, int32_t *ids) {
    OVER_CHANNEL(wxe_dispatch_names(c, p->iid, iid, names, n, lcid, ids));
}
static uint32_t __stdcall base_invoke(Proxy *p, int32_t id, const void *iid, uint32_t lcid, uint16_t flags, void *in,
                                      void *result, void *exception, uint32_t *bad) {
    OVER_CHANNEL(wxe_dispatch_invoke(c, p->iid, id, iid, lcid, flags, in, result, exception, bad));
}

static uint32_t __stdcall create_proxy(Factory *f, Unknown *outer, const uint8_t *iid, void **buffer, void **out) {
    static const void *const methods[] = {buffer_query, buffer_add, buffer_release, buffer_connect, buffer_disconnect};
    if (buffer) *buffer = NULL;
    if (out) *out = NULL;
    if (!buffer || !out || !iid) return 0x80070057u;
    const ProxyFile *file;
    unsigned at;
    const StubHeader *stub = lookup_id(f, iid, &file, &at);
    if (!stub || !file->proxies[at]) return NO_INTERFACE_HR;
    static const void *const dispatch[] = {base_count, base_info, base_names, base_invoke};
    const int base = foreign_base(file, at);
    if (base < 0 || (int)stub->methods < base) return NOT_IMPL_HR;
    if (stub->methods < 3 || stub->methods > STUBLESS_LIMIT) return NOT_IMPL_HR;
    const Word *header = file->proxies[at];
    const ProxyInfo *info = file->version >= 2 ? (const ProxyInfo *)header[0] : NULL;
    const Word *given = header + (file->version >= 2 ? 2 : 1);
    Proxy *p = wxe_rpc_alloc(sizeof *p + stub->methods * sizeof(Word));
    if (!p) return MEMORY_HR;
    *p = (Proxy){p->table, methods, 1, outer, NULL, info, stub->iid, f};
    p->table[0] = (Word)IUnknown_QueryInterface_Proxy;
    p->table[1] = (Word)IUnknown_AddRef_Proxy;
    p->table[2] = (Word)IUnknown_Release_Proxy;
    for (unsigned i = 3; i < stub->methods; ++i) {
        p->table[i] = given[i];
        if ((int)i < base && !given[i]) {
            p->table[i] = (Word)dispatch[i - 3];
            continue;
        }
        if (given[i] && given[i] != (Word)-1) continue;
        if (!info || info->offsets[i] == 0xffff) {
            wxe_rpc_free(p);
            return NOT_IMPL_HR;
        }
        p->table[i] = (Word)(wxe_ndr_thunks + 16 * (i - 3));
    }
    if (!outer) p->outer = (Unknown *)&p->buffer;
    factory_add(f);
    p->outer->vt->add(p->outer); // the reference of *out
    *buffer = &p->buffer;
    *out = p;
    return 0;
}

// Stubs. Only the interpreter can report an error in place of an exception,
// so Invoke lends it a place for that in the runtime's part of the message.
static const StubHeader *header_of(const ComStub *s) { return (const StubHeader *)s->vt - 1; }
uint32_t WIN(CStdStubBuffer_QueryInterface, 12)
    CStdStubBuffer_QueryInterface(ComStub *s, const void *iid, void **out) {
    if (!out) return POINTER_HR;
    *out = NULL;
    if (!iid || (!same_id(iid, iid_unknown) && !same_id(iid, iid_stub_buffer))) return NO_INTERFACE_HR;
    __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED);
    *out = s;
    return 0;
}
uint32_t WIN(CStdStubBuffer_AddRef, 4) CStdStubBuffer_AddRef(ComStub *s) {
    return (uint32_t)__atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED);
}
uint32_t WIN(CStdStubBuffer_Connect, 8) CStdStubBuffer_Connect(ComStub *s, Unknown *server) {
    void *found = NULL;
    if (!server) return 0x80070057u;
    uint32_t hr = server->vt->query(server, header_of(s)->iid, &found);
    if (hr >> 31) return hr;
    Unknown *old = __atomic_exchange_n(&s->server, found, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
    return 0;
}
void WIN(CStdStubBuffer_Disconnect, 4) CStdStubBuffer_Disconnect(ComStub *s) {
    Unknown *old = __atomic_exchange_n(&s->server, NULL, __ATOMIC_ACQ_REL);
    if (old) old->vt->release(old);
}
uint32_t WIN(NdrCStdStubBuffer_Release, 8) NdrCStdStubBuffer_Release(ComStub *s, Factory *f) {
    uint32_t refs = (uint32_t)__atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        CStdStubBuffer_Disconnect(s);
        wxe_rpc_free(s);
        if (f) factory_release(f);
    }
    return refs;
}
static uint32_t __stdcall stub_release(ComStub *s) { return NdrCStdStubBuffer_Release(s, s->factory); }
Word WIN(CStdStubBuffer_IsIIDSupported, 8) CStdStubBuffer_IsIIDSupported(ComStub *s, const void *iid) {
    if (!iid || !same_id(iid, header_of(s)->iid)) return 0;
    CStdStubBuffer_AddRef(s);
    return (Word)s;
}
uint32_t WIN(CStdStubBuffer_CountRefs, 4) CStdStubBuffer_CountRefs(ComStub *s) { return s->server ? 1 : 0; }
uint32_t WIN(CStdStubBuffer_DebugServerQueryInterface, 8)
    CStdStubBuffer_DebugServerQueryInterface(ComStub *s, void **out) {
    if (!out) return POINTER_HR;
    *out = s->server;
    return *out ? 0 : 0x8000ffffu;
}
void WIN(CStdStubBuffer_DebugServerRelease, 8) CStdStubBuffer_DebugServerRelease(ComStub *s, void *object) {
    (void)s, (void)object; // DebugServerQueryInterface lends the pointer
}

typedef struct { uint32_t magic, error; } Outcome;
enum { OUTCOME = 0x4e445255 };
static uint32_t com_dispatch(ComStub *s, Channel *channel, RPC_MESSAGE *m, uint32_t *phase) {
    const StubHeader *h = header_of(s);
    const Interpreter *info = h->info;
    Unknown *server = s->server;
    uint32_t proc = m->ProcNum & 0x7fff;
    if (!server) return DISCONNECTED;
    if (m->DataRepresentation != 0x10 || proc < 3 || proc >= h->methods || !info || !info->stub ||
        !info->procedures || !info->offsets || info->offsets[proc] == 0xffff)
        return failure(BAD_STUB);
    // A table of routines in place of the methods comes from [call_as].
    if (info->thunks || info->managers) return failure(UNSUPPORTED_TYPE);
    Frame f;
    unsigned error = describe(&f, info->stub, info->procedures + info->offsets[proc]);
    if (error) return failure(error);
    if (!f.object || f.proc != proc) return failure(BAD_STUB);
    f.args[0] = (Word)server;
    Stream request = {m->Buffer, m->BufferLength, 0};
    if (!(error = decode(&f, &request, IN))) error = provide(&f);
    uint32_t hr = failure(error);
    if (!hr) {
        if (phase) *phase = 1; // STUB_CALL_SERVER
        server->vt->add(server);
        f.args[f.words - 1] = invoke(((const Word *)server->vt)[proc], f.args, f.words - 1);
        server->vt->release(server);
        if (phase) *phase = 2; // STUB_MARSHAL
        Stream reply = {wxe_rpc_alloc(WXE_RPC_MAX_BYTES), WXE_RPC_MAX_BYTES, 0};
        hr = reply.data ? failure(encode(&f, &reply, OUT, WRITE)) : MEMORY_HR;
        if (!hr) {
            m->BufferLength = reply.pos;
            hr = channel->vt->get(channel, m, h->iid);
            if (!(hr >> 31)) {
                bytes(m->Buffer, reply.data, reply.pos);
                hr = 0;
            }
        }
        wxe_rpc_free(reply.data);
        release_outputs(&f);
    }
    discard(&f.ndr, 1);
    return hr;
}
long WIN(NdrStubCall2, 16) NdrStubCall2(ComStub *s, Channel *channel, RPC_MESSAGE *m, uint32_t *phase) {
    uint32_t hr = com_dispatch(s, channel, m, phase);
    Outcome *o = m->ReservedForRuntime;
    if (o && o->magic == OUTCOME) o->error = hr;
    else if (hr) RaiseException(hr, 0, 0, NULL);
    return 0;
}
// Stands in a stub's table for the methods of a base in another proxy file.
void WIN(NdrStubForwardingFunction, 16)
    NdrStubForwardingFunction(ComStub *s, Channel *channel, RPC_MESSAGE *m, uint32_t *phase) {
    Unknown *server = s->server;
    if (phase) *phase = 1;
    uint32_t hr = server ? wxe_dispatch_serve(server, channel, m, header_of(s)->iid) : DISCONNECTED;
    if (phase) *phase = 2;
    Outcome *o = m->ReservedForRuntime;
    if (o && o->magic == OUTCOME) o->error = hr;
    else if (hr) RaiseException(hr, 0, 0, NULL);
}
uint32_t WIN(NdrCStdStubBuffer2_Release, 8) NdrCStdStubBuffer2_Release(ComStub *s, Factory *f) {
    return NdrCStdStubBuffer_Release(s, f);
}
uint32_t WIN(CStdStubBuffer_Invoke, 12) CStdStubBuffer_Invoke(ComStub *s, RPC_MESSAGE *m, Channel *channel) {
    typedef void (__stdcall *Routine)(ComStub *, Channel *, RPC_MESSAGE *, uint32_t *);
    if (!m || !channel) return 0x80070057u;
    const StubHeader *h = header_of(s);
    uint32_t proc = m->ProcNum & 0x7fff, phase = 0;
    if (proc < 3 || proc >= h->methods) return failure(BAD_STUB);
    if (!h->dispatch) return com_dispatch(s, channel, m, &phase);
    if (!h->dispatch[proc]) return failure(BAD_STUB);
    Outcome outcome = {OUTCOME, 0};
    void *kept = m->ReservedForRuntime;
    m->ReservedForRuntime = &outcome;
    ((Routine)h->dispatch[proc])(s, channel, m, &phase);
    m->ReservedForRuntime = kept;
    return outcome.error;
}

static uint32_t __stdcall create_stub(Factory *f, const uint8_t *iid, Unknown *server, void **out) {
    static const Word methods[10] = {
        (Word)CStdStubBuffer_QueryInterface, (Word)CStdStubBuffer_AddRef, (Word)stub_release,
        (Word)CStdStubBuffer_Connect, (Word)CStdStubBuffer_Disconnect, (Word)CStdStubBuffer_Invoke,
        (Word)CStdStubBuffer_IsIIDSupported, (Word)CStdStubBuffer_CountRefs,
        (Word)CStdStubBuffer_DebugServerQueryInterface, (Word)CStdStubBuffer_DebugServerRelease};
    if (!out) return 0x80070057u;
    *out = NULL;
    const ProxyFile *file;
    unsigned at;
    const StubHeader *header = iid ? lookup_id(f, iid, &file, &at) : NULL;
    if (!header) return NO_INTERFACE_HR;
    if (foreign_base(file, at) < 0) return NOT_IMPL_HR;
    ComStub *s = wxe_rpc_alloc(sizeof *s);
    if (!s) return MEMORY_HR;
    *s = (ComStub){.vt = s->table, .refs = 1, .factory = f, .header = *header};
    // Tables of a newer MIDL leave the methods of CStdStubBuffer empty.
    const Word *given = (const Word *)(header + 1);
    for (unsigned i = 0; i < 10; ++i) s->table[i] = given[i] ? given[i] : methods[i];
    factory_add(f);
    uint32_t hr = server ? CStdStubBuffer_Connect(s, server) : 0;
    if (hr) ((Unknown *)s)->vt->release(s);
    else *out = s;
    return hr;
}

uint32_t WIN(NdrDllGetClassObject, 24)
    NdrDllGetClassObject(const uint8_t *id, const void *iid, void **out, const ProxyFile *const *files,
                         const uint8_t *own, Factory *factory) {
    static const void *const methods[] = {factory_query, factory_add, factory_release, create_proxy, create_stub};
    if (!out) return 0x80070057u;
    *out = NULL;
    if (!id || !iid || !files || !factory) return 0x80070057u;
    const Factory probe = {.files = files};
    const ProxyFile *file;
    unsigned at;
    if (!(own && same_id(id, own)) && !lookup_id(&probe, id, &file, &at))
        return 0x80040111u; // CLASS_E_CLASSNOTAVAILABLE
    factory->files = files;
    __atomic_store_n(&factory->vt, (const void *)methods, __ATOMIC_RELEASE);
    return factory_query(factory, iid, out);
}
// S_OK only without a proxy, a stub or a reference to the factory itself.
uint32_t WIN(NdrDllCanUnloadNow, 4) NdrDllCanUnloadNow(Factory *factory) {
    return factory && __atomic_load_n(&factory->refs, __ATOMIC_ACQUIRE) ? 1 : 0;
}
