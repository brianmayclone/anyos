// SPDX-License-Identifier: MIT
// COM between processes of one user. Each process has an endpoint of its own
// in the kernel's local RPC, and one more for each class that it serves. A
// message names an exported object by number, never by address. The server
// keeps an object for as long as a living client holds references to it, and
// calls it in its own apartment.
#pragma once
void *wxe_rpc_alloc(uint32_t);
void wxe_rpc_free(void *);
int API GetExitCodeProcess(uintptr_t, u32 *);
#include "win32/system_proxy.h"
int wxe_pump_activation(void);
int API CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, u32, void *, const uint16_t *, void *, void *);
#ifdef _M_IX86
uintptr_t API CreateThread(void *, uintptr_t, u32 (API *)(void *), void *, u32, u32 *);
int API CloseHandle(uintptr_t);
u32 API CoCreateGuid(void *);
static u32 bus(u32 op, const void *a, const void *b, const void *c) { return wxe_call(0x2c1, op, U(a), U(b), U(c)); }
#else
__declspec(dllimport) uintptr_t CreateThread(void *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
int CloseHandle(uintptr_t);
__declspec(dllimport) u32 WxeRpc(u32, uintptr_t, uintptr_t, uintptr_t);
static u32 bus(u32 op, const void *a, const void *b, const void *c) {
    return WxeRpc(op, (uintptr_t)a, (uintptr_t)b, (uintptr_t)c);
}
#endif

enum {
    BUS_PROBE = 3, BUS_SEND = 4, BUS_RECEIVE = 5, BUS_REPLY = 6, BUS_OPEN = 10, BUS_NEXT = 11, BUS_CLOSE = 12,
    BUS_PENDING = 997, BUS_UNAVAILABLE = 1722, BUS_LIMIT = 256 * 1024,
    OP_ACTIVATE = 1, OP_QUERY, OP_CREATE, OP_LOCK, OP_RELEASE, OP_PASS, OP_CLAIM,
    TRANSIT_TIME = 300000, // a reference in a message that nobody received
    REMOTE_NAME = 48, REMOTE_WORKERS = 32,
    GONE = 0x80010108u, NO_IID = 0x80004002u, NO_PROXY = 0x80040155u, NO_MEMORY = 0x8007000eu
};
typedef struct {
    Guid iid; // zero for the operations above
    u32 version, proc, service, level, size, status, id, principal;
} BusPacket;
_Static_assert(sizeof(BusPacket) == 48, "RPC packet");
typedef struct { u32 object, count; Guid iid, class; uint16_t client[REMOTE_NAME]; } Control;
typedef struct { u32 status, object, identity; uint16_t server[REMOTE_NAME]; } Reference;
typedef struct { u32 object, status; } CallHeader; // before the NDR data; in a request, the RPC_C_IMP_LEVEL
// An interface pointer in a message. Its token holds the object until the
// receiver claims the reference for itself. The token of a table stays and
// serves any number of receivers until somebody releases it.
typedef struct { Guid iid, token; u32 magic, object, identity; uint16_t server[REMOTE_NAME]; } Packed;
enum { PACKED = 0x46455257, PACKED_TABLE = 0x54455257 };
_Static_assert(sizeof(Packed) == WXE_COM_REFERENCE, "size of a packed reference, also in rpc.h");

static const Guid remote_unknown = {{[8] = 0xc0, [15] = 0x46}};
static const Guid remote_factory = {{1, [8] = 0xc0, [15] = 0x46}};
static const Guid proxy_factory_id = {{0xd0, 0x69, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a}};
static const Guid control_id;

// ---- Names
static uint16_t own_name[REMOTE_NAME];
static int own_state; // 0 none, 1 being opened, 2 open
static void endpoint_of(const Guid *id, uint16_t *out) {
    __builtin_memcpy(out, L"wxe-com:", 16);
    StringFromGUID2(id->bytes, out + 8, 39);
}
static void token_of(const Guid *id, int table, uint16_t *out) {
    endpoint_of(id, out);
    __builtin_memcpy(out, table ? L"wxe-tab:" : L"wxe-ref:", 16);
}
static int same_name(const uint16_t *a, const uint16_t *b) {
    for (u32 i = 0; i < REMOTE_NAME; ++i) {
        if (a[i] != b[i]) return 0;
        if (!a[i]) return 1;
    }
    return 0;
}
static u32 bus_error(u32 e) {
    if (!e) return 0;
    if (e == 1715) e = BUS_UNAVAILABLE;
    return 0x80070000u | (e & 0xffff);
}

// ---- Proxies and stubs of an interface
typedef struct ProxyClass { struct ProxyClass *next; Guid iid, class; } ProxyClass;
static ProxyClass *proxy_classes;
uint32_t WIN(CoRegisterPSClsid, 8) CoRegisterPSClsid(const Guid *iid, const Guid *class) {
    if (!iid || !class) return INVALID_ARG;
    ProxyClass *p = malloc(sizeof *p);
    if (!p) return NO_MEMORY;
    enter();
    *p = (ProxyClass){proxy_classes, *iid, *class};
    proxy_classes = p;
    leave();
    return 0;
}
uint32_t WIN(CoGetPSClsid, 8) CoGetPSClsid(const Guid *iid, Guid *class) {
    if (!iid || !class) return INVALID_ARG;
    enter();
    ProxyClass *p = proxy_classes;
    while (p && !equal_id(&p->iid, iid)) p = p->next;
    if (p) *class = p->class;
    leave();
    if (p || wxe_manifest_proxy(iid, class)) return 0;
    if (wxe_system_proxy_class(iid, class)) return 0;
    uint16_t key[80] = L"Interface\\", text[39];
    if (StringFromGUID2(iid->bytes, key + 10, 39) != 39) return INVALID_ARG;
    __builtin_memcpy(key + 48, L"\\ProxyStubClsid32", sizeof L"\\ProxyStubClsid32");
    if (class_string(key, NULL, text, 39) || parse_class(text, class)) return NO_PROXY;
    return 0;
}
typedef struct {
    Vtable base; // its fourth slot is CreateProxy
    u32 (API *stub)(Object *, const Guid *, Object *, void **);
} ProxyFactoryMethods;
static u32 proxy_factory(const Guid *iid, Object **out) {
    Guid class;
    void *found = NULL;
    u32 hr = CoGetPSClsid(iid, &class);
    if (!hr) found = wxe_system_proxy_factory(&class);
    if (!hr && !found) hr = CoGetClassObject(&class, INPROC_SERVER, NULL, &proxy_factory_id, &found);
    *out = found;
    if (!hr && !found) hr = NO_PROXY;
    return hr;
}

// ---- Server: exported interfaces
typedef struct Holder { struct Holder *next; u32 refs, locks, since; uint16_t client[REMOTE_NAME]; } Holder;
typedef struct Export {
    struct Export *next;
    u32 id, identity, apartment, busy, dead;
    u32 agile, refused; // any thread may call it; why no other process can
    u32 unlock; // LockServer calls that ended clients never took back
    Object *unknown, *iface, *stub, *external;
    Guid iid;
    Holder *holders;
} Export;
static Export *exports;
static u32 export_sequence;

// A server that closes itself counts its clients with IExternalConnection.
static const Guid remote_external = {{0x19, [8] = 0xc0, [15] = 0x46}};
enum { CONNECTION_STRONG = 1 };
static void connection_open(Export *e) {
    void *found = NULL;
    if (e->unknown->vt->query(e->unknown, &remote_external, &found) || !found) return;
    e->external = found;
    ((u32 (API *)(Object *, u32, u32))((void *const *)e->external->vt)[3])(e->external, CONNECTION_STRONG, 0);
}
static void connection_close(Export *e) {
    if (!e->external) return;
    ((u32 (API *)(Object *, u32, u32, int))((void *const *)e->external->vt)[4])(e->external, CONNECTION_STRONG, 0, 1);
    e->external->vt->release(e->external);
}

static void export_free(Export *e) {
    connection_close(e);
    if (e->stub) {
        ((void (API *)(Object *))((void *const *)e->stub->vt)[4])(e->stub); // Disconnect
        e->stub->vt->release(e->stub);
    }
    if (e->iface) e->iface->vt->release(e->iface);
    if (e->unknown) e->unknown->vt->release(e->unknown);
    while (e->holders) {
        Holder *h = e->holders;
        e->holders = h->next;
        free(h);
    }
    free(e);
}
// Frees what no client holds any more. Runs in the apartment of the objects.
static void factory_unlock(Object *factory) {
    ((u32 (API *)(Object *, int))((void *const *)factory->vt)[4])(factory, 0);
}
static int export_collect(u32 apartment) {
    int found = 0;
    for (;;) {
        enter();
        Export *e = exports;
        while (e && (e->apartment != apartment || !e->unlock)) e = e->next;
        if (e) --e->unlock, ++e->busy;
        leave();
        if (!e) break;
        factory_unlock(e->iface);
        enter();
        --e->busy;
        leave();
    }
    for (;;) {
        enter();
        Export **at = &exports;
        while (*at && (((*at)->apartment != apartment && !(*at)->agile) || (*at)->busy || (*at)->unlock || ((*at)->holders && !(*at)->dead))) at = &(*at)->next;
        Export *e = *at;
        if (e) *at = e->next;
        leave();
        if (!e) return found;
        export_free(e);
        found = 1;
    }
}
static Export *export_pin(u32 id) {
    Export *e = exports;
    while (e && (e->id != id || e->dead)) e = e->next;
    if (e) ++e->busy;
    return e;
}
static void export_unpin(Export *e) {
    enter();
    --e->busy;
    leave();
}
static int export_hold(Export *e, const uint16_t *client) {
    Holder *h = e->holders;
    while (h && !same_name(h->client, client)) h = h->next;
    if (h) return h->refs != UINT32_MAX && ++h->refs;
    if (!(h = malloc(sizeof *h))) return 0;
    *h = (Holder){e->holders, 1, 0, GetTickCount(), {0}};
    __builtin_memcpy(h->client, client, sizeof h->client);
    e->holders = h;
    return 1;
}
// An agile object needs no stub, as long as it stays in this process, nor does
// one with a marshaler of its own.
static u32 export_object(Object *object, const Guid *iid, const uint16_t *client, u32 apartment, int agile, int custom, Reference *out) {
    u32 refused = 0;
    void *unknown = NULL, *iface = NULL, *stub = NULL;
    u32 hr = object->vt->query(object, iid, &iface);
    if (hr >> 31 || !iface) return hr >> 31 ? hr : NO_IID;
    hr = object->vt->query(object, &remote_unknown, &unknown);
    if (!(hr >> 31) && unknown && !equal_id(iid, &remote_unknown) && !equal_id(iid, &remote_factory)) {
        Object *factory;
        hr = proxy_factory(iid, &factory);
        if (!hr) {
            hr = ((const ProxyFactoryMethods *)factory->vt)->stub(factory, iid, iface, &stub);
            factory->vt->release(factory);
        }
        if (hr >> 31 && (agile || custom)) refused = hr, hr = 0;
        if (hr) com_log("interface", iid, "cannot leave its apartment:", hr);
    }
    Export *e = hr >> 31 ? NULL : malloc(sizeof *e);
    if (!e) {
        if (stub) ((Object *)stub)->vt->release(stub);
        ((Object *)iface)->vt->release(iface);
        if (unknown) ((Object *)unknown)->vt->release(unknown);
        return hr >> 31 ? hr : NO_MEMORY;
    }
    *e = (Export){.apartment = apartment, .unknown = unknown, .iface = iface, .stub = stub, .iid = *iid,
                  .agile = (u32)agile, .refused = refused};
    if (unknown) connection_open(e);
    enter();
    Export *same = NULL;
    for (Export *x = exports; x; x = x->next) {
        if (x->unknown != unknown || x->apartment != apartment || x->dead) continue;
        e->identity = x->identity;
        if (equal_id(&x->iid, iid)) same = x;
    }
    Export *use = same ? same : e;
    int held = export_hold(use, client);
    if (held && !same) {
        e->id = ++export_sequence;
        if (!e->identity) e->identity = e->id;
        e->next = exports;
        exports = e;
    }
    if (held) {
        out->object = use->id;
        out->identity = use->identity;
    }
    leave();
    if (same || !held) export_free(e);
    if (!held) return NO_MEMORY;
    __builtin_memcpy(out->server, own_name, sizeof own_name);
    return 0;
}
static void export_drop(u32 id, const uint16_t *client, u32 count) {
    u32 owner = 0;
    enter();
    for (Export *e = exports; e; e = e->next) {
        if (e->id != id) continue;
        owner = e->apartment;
        for (Holder **at = &e->holders; *at; at = &(*at)->next) {
            Holder *h = *at;
            if (!same_name(h->client, client)) continue;
            h->refs = count < h->refs ? h->refs - count : 0;
            // A living client can take its lock back through another reference.
            if (!h->refs && (!h->locks || count == UINT32_MAX)) {
                e->unlock += h->locks;
                *at = h->next;
                free(h);
            }
            break;
        }
        break;
    }
    leave();
    if (owner && owner != GetCurrentThreadId()) news_tell(owner);
}
// A client that ended without releasing leaves its endpoint closed.
static void export_sweep(void) {
    for (u32 skip = 0;; ++skip) {
        uint16_t name[REMOTE_NAME];
        u32 n = 0, id = 0, since = 0;
        enter();
        for (Export *e = exports; e && !id; e = e->next)
            for (Holder *h = e->holders; h && !id; h = h->next)
                if (n++ == skip) {
                    id = e->id;
                    since = h->since;
                    __builtin_memcpy(name, h->client, sizeof name);
                }
        leave();
        if (!id) break;
        if (name[4] == 't') continue; // the token of a table
        const int transit = name[4] == 'r'; // not "wxe-com:"
        if (transit ? GetTickCount() - since > TRANSIT_TIME : bus(BUS_PROBE, name, NULL, NULL) == BUS_UNAVAILABLE) {
            Guid token;
            export_drop(id, name, UINT32_MAX);
            if (transit && !parse_class(name + 8, &token)) custom_drop(&token);
            --skip;
        }
    }
    export_collect(0);
}

// The channel that a stub answers through
typedef struct { const void *const *vt; uint8_t *reply; } ReplyChannel;
typedef struct {
    uintptr_t handle;
    u32 representation;
    void *buffer;
    u32 bytes, method;
    void *reserved[5];
    u32 flags;
} OleMessage;
_Static_assert(sizeof(OleMessage) == (sizeof(void *) == 8 ? 80 : 44), "RPCOLEMESSAGE");
static const Guid channel_id = {{0x20, 0xe6, 0x30, 0xd5, 0x24, 0x46, 0x1a, 0x10, 0xa9, 0x8a, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a}};
static u32 API channel_query(Object *c, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || (!equal_id(iid, &remote_unknown) && !equal_id(iid, &channel_id))) return NO_IID;
    c->vt->add_ref(c);
    *out = c;
    return 0;
}
static u32 API reply_refs(Object *c) { (void)c; return 1; } // lives as long as the call
static u32 API reply_buffer(ReplyChannel *c, OleMessage *m, const Guid *iid) {
    (void)iid;
    if (m->bytes > BUS_LIMIT - sizeof(CallHeader)) return NO_MEMORY;
    uint8_t *p = wxe_rpc_alloc(m->bytes + sizeof(CallHeader));
    if (!p) return NO_MEMORY;
    wxe_rpc_free(c->reply);
    c->reply = p;
    m->buffer = p + sizeof(CallHeader);
    return 0;
}
static u32 API reply_send(ReplyChannel *c, OleMessage *m, u32 *status) {
    (void)c; (void)m; (void)status;
    return 0x8000ffffu;
}
static u32 API reply_free(ReplyChannel *c, OleMessage *m) {
    wxe_rpc_free(c->reply);
    c->reply = NULL;
    m->buffer = NULL;
    return 0;
}
static u32 API channel_context(void *c, u32 *context, void **data) {
    (void)c;
    if (context) *context = 0; // MSHCTX_LOCAL
    if (data) *data = NULL;
    return 0;
}
static u32 API channel_connected(void *c) { (void)c; return 0; }
static const void *const reply_methods[] = {channel_query, reply_refs, reply_refs, reply_buffer, reply_send, reply_free,
                                            channel_context, channel_connected};

// ---- Server: calls
typedef struct Job {
    struct Job *next;
    BusPacket *packet;
    uint8_t *data, *reply;
    u32 apartment, size, state; // 0 waits, 1 runs, 2 done
    u32 thread, answered;       // that runs the call
    u32 worker;                 // that took it and waits for its end
    u32 impersonating, level;   // SecurityIdentification or SecurityImpersonation
} Job;
static Job *jobs;

static Registration *class_find(const Guid *id) { // with the lock held
    Registration *match = NULL;
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r)
        if (r->object && r->cookie && r->published && !r->claimed && !(r->mode & SUSPENDED) && equal_id(&r->id, id) &&
            (!match || r->cookie > match->cookie))
            match = r;
    return match;
}
static u32 job_control(const Control *c, u32 op, u32 apartment, Reference *out) {
    u32 hr = 0;
    if (op == OP_ACTIVATE) {
        enter();
        int taken = 0;
        Registration *r = class_find(&c->class);
        if (r && r->apartment == apartment) {
            ++r->readers;
            taken = r->claimed = !(r->mode & (MULTIPLEUSE | MULTI_SEPARATE));
        } else r = NULL;
        leave();
        if (!r) return CLASS_NOT_REG;
        if (taken) remote_withdraw(&c->class);
        hr = export_object(r->object, &c->iid, c->client, apartment, 0, 0, out);
        enter();
        --r->readers;
        Object *drop = detach(r);
        leave();
        if (drop) drop->vt->release(drop);
        return hr;
    }
    if (op == OP_RELEASE) {
        export_drop(c->object, c->client, c->count);
        export_collect(apartment);
        return 0;
    }
    if (op == OP_PASS || op == OP_CLAIM) { // the class field is the token
        uint16_t token[REMOTE_NAME] = {0};
        token_of(&c->class, c->count != 0, token); // here the count says that it is a table's
        hr = GONE;
        enter();
        for (Export *e = exports; e; e = e->next) {
            if (e->id != c->object || e->dead) continue;
            Holder *h = e->holders;
            while (h && !same_name(h->client, token)) h = h->next;
            if (op == OP_CLAIM && !h) break;
            if (e->refused) {
                hr = e->refused;
                break;
            }
            out->object = e->id;
            out->identity = e->identity;
            hr = export_hold(e, op == OP_CLAIM ? c->client : token) ? 0 : NO_MEMORY;
            break;
        }
        leave();
        if (!hr && op == OP_CLAIM && !c->count) {
            export_drop(c->object, token, 1);
            custom_drop(&c->class);
        }
        __builtin_memcpy(out->server, own_name, sizeof own_name);
        return hr;
    }
    enter();
    Export *e = export_pin(c->object);
    leave();
    if (!e) return GONE;
    if (op == OP_QUERY) {
        hr = export_object(e->unknown, &c->iid, c->client, apartment, 0, 0, out);
    } else if (!equal_id(&e->iid, &remote_factory)) {
        hr = NO_IID;
    } else if (op == OP_CREATE) {
        void *made = NULL;
        hr = e->iface->vt->create(e->iface, NULL, &c->iid, &made);
        if (!(hr >> 31) && !made) hr = NO_IID;
        if (!(hr >> 31)) {
            u32 passed = export_object(made, &c->iid, c->client, apartment, 0, 0, out);
            if (passed) hr = passed;
        }
        if (made) ((Object *)made)->vt->release(made);
    } else if (op == OP_LOCK) {
        hr = ((u32 (API *)(Object *, int))((void *const *)e->iface->vt)[4])(e->iface, c->count != 0);
        enter();
        for (Holder *h = hr >> 31 ? NULL : e->holders; h; h = h->next)
            if (same_name(h->client, c->client)) {
                if (c->count) ++h->locks;
                else if (h->locks) --h->locks;
            }
        leave();
    } else hr = INVALID_ARG;
    export_unpin(e);
    return hr;
}
static void job_run(Job *j) {
    BusPacket *p = j->packet;
    if (equal_id(&p->iid, &control_id)) {
        Reference *out = wxe_rpc_alloc(sizeof *out);
        if (!out) return;
        *out = (Reference){0};
        Control *c = (Control *)j->data;
        c->client[REMOTE_NAME - 1] = 0;
        out->status = outside_calls();
        if (!out->status || p->proc == OP_RELEASE) out->status = job_control(c, p->proc, j->apartment, out);
        j->reply = (uint8_t *)out;
        j->size = sizeof *out;
        return;
    }
    CallHeader *head = (CallHeader *)j->data;
    ReplyChannel channel = {reply_methods, NULL};
    // The kernel tells in the service field whether the caller is restricted.
    j->level = p->service || head->status < IMP_IMPERSONATE ? 1 : 2;
    OleMessage m = {.representation = 0x10, .buffer = head + 1, .bytes = p->size - sizeof *head, .method = p->proc};
    u32 hr = outside_calls();
    Export *e = NULL;
    if (!hr) {
        enter();
        e = export_pin(head->object);
        leave();
        hr = !e || e->apartment != j->apartment || !e->stub || !equal_id(&e->iid, &p->iid) ? GONE : 0;
    }
    if (!hr)
        hr = ((u32 (API *)(Object *, OleMessage *, void *))((void *const *)e->stub->vt)[5])(e->stub, &m, &channel);
    if (e) export_unpin(e);
    int answered = !(hr >> 31) && channel.reply;
    if (!answered) {
        wxe_rpc_free(channel.reply);
        if (!(channel.reply = wxe_rpc_alloc(sizeof *head))) return;
        if (!hr) hr = 0x800706f7u; // RPC_X_BAD_STUB_DATA
    }
    *(CallHeader *)channel.reply = (CallHeader){0, answered ? 0 : hr};
    j->reply = channel.reply;
    j->size = sizeof *head + (answered ? m.bytes : 0);
}
// The thread that ran a call also answers it. A server may end as soon as the
// call returns, and the client must still get its answer.
static void job_reply(Job *j, u32 hr) {
    if (!hr && !j->reply) hr = GONE;
    int control = equal_id(&j->packet->iid, &control_id);
    Reference failed = {.status = hr};
    CallHeader refused = {0, hr};
    j->packet->status = 0;
    j->packet->size = j->reply ? j->size : control ? sizeof failed : sizeof refused;
    bus(BUS_REPLY, j->packet, j->reply ? (void *)j->reply : control ? (void *)&failed : (void *)&refused, NULL);
    j->answered = 1;
}
// Whether a call waits for the calling single-threaded apartment.
int wxe_calls_waiting(void) {
    if (!__atomic_load_n(&jobs, __ATOMIC_ACQUIRE)) return 0;
    u32 apartment = GetCurrentThreadId();
    enter();
    Job *j = jobs;
    while (j && (j->apartment != apartment || j->state)) j = j->next;
    leave();
    return j != NULL;
}
// Serves the calls for objects of the calling single-threaded apartment.
static int remote_pump(void) {
    if (!__atomic_load_n(&jobs, __ATOMIC_ACQUIRE) && !__atomic_load_n(&exports, __ATOMIC_ACQUIRE)) return 0;
    int type, qualifier, handled = 0;
    if (CoGetApartmentType(&type, &qualifier) || type == 1) return 0;
    u32 apartment = GetCurrentThreadId();
    for (;;) {
        enter();
        Job *j = jobs;
        while (j && (j->apartment != apartment || j->state)) j = j->next;
        if (j) j->state = 1, j->thread = apartment;
        leave();
        if (!j) break;
        job_run(j);
        job_reply(j, 0);
        const u32 worker = j->worker; // the job is gone once it is done
        __atomic_store_n(&j->state, 2, __ATOMIC_RELEASE);
        news_tell(worker);
        handled = 1;
    }
    export_collect(apartment);
    return handled;
}
// Finds the apartment of the call. Under the same lock, a call for another
// one joins its queue, so an apartment that ends cannot miss it.
static u32 job_admit(Job *j) {
    const BusPacket *p = j->packet;
    u32 id = ((const u32 *)j->data)[0], hr = 0;
    enter();
    if (equal_id(&p->iid, &control_id) && p->proc == OP_ACTIVATE) {
        Registration *r = class_find(&((const Control *)j->data)->class);
        if (r) j->apartment = r->apartment;
        else hr = CLASS_NOT_REG;
    } else if (!equal_id(&p->iid, &control_id) || (p->proc != OP_PASS && p->proc != OP_CLAIM)) {
        Export *e = exports;
        while (e && (e->id != id || e->dead)) e = e->next;
        if (e) j->apartment = e->apartment;
        else hr = GONE;
    }
    j->worker = GetCurrentThreadId();
    if (!hr) {
        if (!j->apartment) j->state = 1, j->thread = GetCurrentThreadId();
        j->next = jobs;
        jobs = j;
    }
    leave();
    return hr;
}
static void job_serve(BusPacket *p, uint8_t *data) {
    int control = equal_id(&p->iid, &control_id);
    Job j = {.packet = p, .data = data};
    u32 hr = p->size < sizeof(CallHeader) || (control && p->size != sizeof(Control)) ? INVALID_ARG : job_admit(&j);
    if (!hr) {
        if (!j.apartment) {
            job_run(&j);
            job_reply(&j, 0);
        } else {
            news_tell(j.apartment);
            for (;;) {
                u32 seen = news_number();
                if (__atomic_load_n(&j.state, __ATOMIC_ACQUIRE) == 2) break;
                news_wait(seen, 0, NULL, NEWS_ANSWER);
            }
        }
        enter();
        Job **at = &jobs;
        while (*at != &j) at = &(*at)->next;
        *at = j.next;
        leave();
    }
    if (!j.answered) job_reply(&j, hr);
    wxe_rpc_free(j.reply);
}
// One thread waits for calls. When it takes one, another begins to wait.
static u32 worker_count, worker_idle;
static u32 API remote_worker(void *unused) {
    (void)unused;
    uint8_t *data = wxe_rpc_alloc(BUS_LIMIT);
    u32 swept = GetTickCount();
    while (data) {
        BusPacket p = {.proc = 0};
        u32 seen = news_number();
        u32 e = bus(BUS_NEXT, NULL, &p, data);
        if (e == BUS_PENDING) {
            if (GetTickCount() - swept > 2000) {
                export_sweep();
                swept = GetTickCount();
            }
            news_wait(seen, 0, NULL, 1000);
            continue;
        }
        if (e) break;
        enter();
        int more = !--worker_idle && worker_count < REMOTE_WORKERS;
        if (more) ++worker_count, ++worker_idle;
        leave();
        if (more) {
            uintptr_t thread = CreateThread(NULL, 0, remote_worker, NULL, 0, NULL);
            if (thread) CloseHandle(thread);
            else {
                enter();
                --worker_count, --worker_idle;
                leave();
            }
        }
        job_serve(&p, data);
        enter();
        int enough = worker_idle > 0;
        if (enough) --worker_count;
        else ++worker_idle;
        leave();
        if (enough) {
            wxe_rpc_free(data);
            return 0;
        }
    }
    wxe_rpc_free(data);
    enter();
    --worker_count, --worker_idle;
    leave();
    return 0;
}
static u32 remote_open(void) {
    for (;;) {
        enter();
        int state = own_state;
        if (!state) own_state = 1;
        leave();
        if (state == 2) return 0;
        if (!state) break;
        Sleep(1);
    }
    Guid id;
    u32 hr = CoCreateGuid(&id);
    if (!hr) {
        endpoint_of(&id, own_name);
        hr = bus_error(bus(BUS_OPEN, own_name, NULL, NULL));
    }
    if (!hr) {
        worker_count = worker_idle = 1;
        uintptr_t thread = CreateThread(NULL, 0, remote_worker, NULL, 0, NULL);
        if (thread) CloseHandle(thread);
        else {
            worker_count = worker_idle = 0;
            bus(BUS_CLOSE, own_name, NULL, NULL);
            hr = NO_MEMORY;
        }
    }
    __atomic_store_n(&own_state, hr ? 0 : 2, __ATOMIC_RELEASE);
    return hr;
}
static u32 remote_publish(const Guid *class) {
    uint16_t name[REMOTE_NAME] = {0};
    u32 hr = remote_open();
    if (hr) return hr;
    endpoint_of(class, name);
    u32 e = bus(BUS_OPEN, name, NULL, NULL);
    return e == 1740 ? 0 : bus_error(e);
}
// Close the name of a class that has no registration left for another client.
// The calls go to the oldest server of a name: a server for a single client
// that kept the name would hide the next one.
static void remote_withdraw(const Guid *class) {
    uint16_t name[REMOTE_NAME] = {0};
    int left = 0;
    enter();
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r)
        left |= r->object && r->cookie && r->published && !r->claimed && equal_id(&r->id, class);
    leave();
    endpoint_of(class, name);
    if (!left) bus(BUS_CLOSE, name, NULL, NULL);
}

// ---- Client
static u32 remote_call(const uint16_t *server, const Guid *iid, u32 proc, const void *data, u32 size, uint8_t **reply,
                       u32 *bytes) {
    BusPacket p = {.iid = *iid, .proc = proc, .size = size};
    int type, qualifier, serve = !CoGetApartmentType(&type, &qualifier) && type != 1;
    *reply = NULL;
    u32 e = bus(BUS_SEND, server, &p, data);
    if (e) return bus_error(e);
    uint8_t *out = wxe_rpc_alloc(BUS_LIMIT);
    if (!out) {
        bus(7, (void *)(uintptr_t)p.id, NULL, NULL);
        return NO_MEMORY;
    }
    for (;;) {
        u32 seen = news_number();
        e = bus(BUS_RECEIVE, (void *)(uintptr_t)p.id, &p, out);
        if (e != BUS_PENDING) break;
        if (serve && wxe_pump_activation()) continue; // the server may call back
        news_wait(seen, 0, NULL, NEWS_ANSWER);
    }
    if (!e) e = p.status;
    if (e) {
        wxe_rpc_free(out);
        return bus_error(e);
    }
    *reply = out;
    *bytes = p.size;
    return 0;
}
static u32 remote_control(const uint16_t *server, u32 op, Control *c, Reference *out) {
    uint8_t *reply;
    u32 bytes, hr = remote_open();
    if (hr) return hr;
    __builtin_memcpy(c->client, own_name, sizeof own_name);
    hr = remote_call(server, &control_id, op, c, sizeof *c, &reply, &bytes);
    if (hr) return hr;
    if (bytes != sizeof *out) hr = 0x800706f7u;
    else __builtin_memcpy(out, reply, sizeof *out);
    wxe_rpc_free(reply);
    out->server[REMOTE_NAME - 1] = 0;
    return hr ? hr : out->status;
}

typedef struct Remote Remote;
typedef struct Facet {
    struct Facet *next;
    Guid iid;
    u32 object, count;
    Object *buffer; // IRpcProxyBuffer
    void *iface;
} Facet;
typedef struct { const void *const *vt; Remote *owner; u32 object; } RemoteFactory;
typedef struct { const void *const *vt; Remote *owner; u32 authentication, impersonation, capabilities; } Blanket;
struct Remote { // the identity of an object in another process
    Object base;
    Remote *next;
    u32 refs, apartment, identity;
    uint16_t server[REMOTE_NAME];
    Facet *facets;
    RemoteFactory factory;
    Blanket blanket;
};
static Remote *remotes;
static u32 remote_apartment(void) {
    int type, qualifier;
    return CoGetApartmentType(&type, &qualifier) || type == 1 ? 0 : GetCurrentThreadId();
}

typedef struct { const void *const *vt; Remote *owner; u32 refs, object, apartment; Guid iid; uint16_t server[REMOTE_NAME]; } CallChannel;
static u32 API call_add(CallChannel *c) { return __atomic_add_fetch(&c->refs, 1, __ATOMIC_RELAXED); }
static u32 API call_release(CallChannel *c) {
    u32 n = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) free(c);
    return n;
}
static u32 API call_buffer(CallChannel *c, OleMessage *m, const Guid *iid) {
    (void)c; (void)iid;
    if (m->bytes > BUS_LIMIT - sizeof(CallHeader)) return NO_MEMORY;
    uint8_t *p = wxe_rpc_alloc(m->bytes + sizeof(CallHeader));
    m->buffer = p ? p + sizeof(CallHeader) : NULL;
    m->representation = 0x10;
    return p ? 0 : NO_MEMORY;
}
static u32 API call_free(CallChannel *c, OleMessage *m) {
    (void)c;
    if (m->buffer) wxe_rpc_free((uint8_t *)m->buffer - sizeof(CallHeader));
    m->buffer = NULL;
    return 0;
}
static u32 API call_send(CallChannel *c, OleMessage *m, u32 *status) {
    uint8_t *reply = NULL;
    u32 bytes = 0, hr = c->apartment != remote_apartment() ? (u32)WRONG_THREAD : 0;
    CallHeader *head = (CallHeader *)((uint8_t *)m->buffer - sizeof *head);
    // The caller holds the proxy and with it the owner of this channel.
    *head = (CallHeader){c->object, c->owner->blanket.impersonation};
    if (!hr) hr = remote_call(c->server, &c->iid, m->method, head, m->bytes + sizeof *head, &reply, &bytes);
    call_free(c, m);
    if (!hr && bytes < sizeof *head) hr = 0x800706f7u;
    if (!hr) hr = ((CallHeader *)reply)->status;
    if (status) *status = hr;
    if (hr) {
        wxe_rpc_free(reply);
        return hr;
    }
    m->buffer = reply + sizeof *head;
    m->bytes = bytes - sizeof *head;
    m->representation = 0x10;
    return 0;
}
static const void *const call_methods[] = {channel_query, call_add, call_release, call_buffer, call_send, call_free,
                                           channel_context, channel_connected};

static u32 API remote_add(Object *o) {
    enter();
    u32 n = ++((Remote *)o)->refs;
    leave();
    return n;
}
static void facet_free(Remote *r, Facet *f) {
    if (f->buffer) {
        ((void (API *)(Object *))((void *const *)f->buffer->vt)[4])(f->buffer); // Disconnect
        f->buffer->vt->release(f->buffer);
    }
    Control c = {.object = f->object, .count = f->count};
    Reference ignored;
    remote_control(r->server, OP_RELEASE, &c, &ignored);
    free(f);
}
static u32 API remote_release(Object *o) {
    Remote *r = (Remote *)o;
    enter();
    u32 n = --r->refs;
    if (!n) {
        Remote **at = &remotes;
        while (*at != r) at = &(*at)->next;
        *at = r->next;
    }
    leave();
    if (n) return n;
    while (r->facets) {
        Facet *f = r->facets;
        r->facets = f->next;
        facet_free(r, f);
    }
    free(r);
    return 0;
}
static Facet *facet_find(Remote *r, const Guid *iid) { // with the lock held
    Facet *f = r->facets;
    while (f && !equal_id(&f->iid, iid)) f = f->next;
    return f;
}
// Takes over the reference that the server counted for this client.
static u32 remote_attach(Remote *r, const Reference *ref, const Guid *iid) {
    enter();
    Facet *have = facet_find(r, iid);
    if (have && have->object == ref->object) ++have->count;
    leave();
    if (have) return 0;
    Facet *f = malloc(sizeof *f);
    if (!f) return NO_MEMORY;
    *f = (Facet){NULL, *iid, ref->object, 1, NULL, NULL};
    u32 hr = 0;
    if (equal_id(iid, &remote_unknown)) {
        f->iface = r;
    } else if (equal_id(iid, &remote_factory)) {
        r->factory.object = ref->object;
        f->iface = &r->factory;
    } else {
        Object *factory;
        hr = proxy_factory(iid, &factory);
        if (hr) com_log("interface", iid, "has no proxy:", hr);
        void *buffer = NULL, *iface = NULL;
        if (!hr) {
            typedef u32 (API *Create)(Object *, void *, const Guid *, void **, void **);
            hr = ((Create)(void *)factory->vt->create)(factory, r, iid, &buffer, &iface);
            factory->vt->release(factory);
        }
        if (!hr) {
            ((Object *)iface)->vt->release(iface); // the identity keeps the proxy, not the reverse
            f->buffer = buffer;
            f->iface = iface;
            CallChannel *c = malloc(sizeof *c);
            hr = c ? 0 : NO_MEMORY;
            if (c) {
                *c = (CallChannel){call_methods, r, 1, ref->object, r->apartment, *iid, {0}};
                __builtin_memcpy(c->server, r->server, sizeof c->server);
                hr = ((u32 (API *)(void *, void *))((void *const *)((Object *)buffer)->vt)[3])(buffer, c); // Connect
                call_release(c);
            }
        }
    }
    enter();
    have = hr ? NULL : facet_find(r, iid);
    if (!hr && !have) {
        f->next = r->facets;
        r->facets = f;
    }
    leave();
    if (hr || have) facet_free(r, f);
    if (hr) com_log("interface", iid, "got no proxy:", hr);
    return hr;
}
static const Guid client_security_id = {{0x3d, 1, [8] = 0xc0, [15] = 0x46}},
                  server_security_id = {{0x3e, 1, [8] = 0xc0, [15] = 0x46}};
static u32 API remote_query(Object *o, const Guid *iid, void **out) {
    // About the proxy itself, not about the object behind it
    static const Guid marshal = {{3, [8] = 0xc0, [15] = 0x46}},
                      agile = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
    Remote *r = (Remote *)o;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || equal_id(iid, &marshal) || equal_id(iid, &agile)) return NO_IID;
    if (r->apartment != remote_apartment()) return WRONG_THREAD;
    if (equal_id(iid, &client_security_id)) {
        remote_add(o);
        *out = &r->blanket;
        return 0;
    }
    for (int asked = 0;; ++asked) {
        enter();
        Facet *f = facet_find(r, iid);
        void *iface = equal_id(iid, &remote_unknown) ? r : f ? f->iface : NULL;
        u32 object = r->facets ? r->facets->object : 0;
        if (iface) ++r->refs;
        leave();
        if (iface) {
            *out = iface;
            return 0;
        }
        if (asked || !object) return GONE;
        Control c = {.object = object, .iid = *iid};
        Reference ref;
        u32 hr = remote_control(r->server, OP_QUERY, &c, &ref);
        if (hr) return hr == (u32)NO_PROXY ? NO_IID : hr;
        if ((hr = remote_attach(r, &ref, iid))) return hr == (u32)NO_PROXY ? NO_IID : hr;
    }
}
static const Vtable remote_methods = {remote_query, remote_add, remote_release, NULL};

static const void *const factory_methods[], *const blanket_methods[];
static u32 remote_import(const Reference *ref, const Guid *iid, void **out) {
    u32 apartment = remote_apartment();
    Remote *fresh = malloc(sizeof *fresh);
    if (!fresh) return NO_MEMORY;
    *fresh = (Remote){.base = {&remote_methods}, .refs = 1, .apartment = apartment, .identity = ref->identity};
    fresh->factory = (RemoteFactory){factory_methods, fresh, 0};
    fresh->blanket = (Blanket){blanket_methods, fresh, 6, IMP_IDENTIFY, 0};
    if (policy.authentication) fresh->blanket.impersonation = policy.impersonation;
    __builtin_memcpy(fresh->server, ref->server, sizeof fresh->server);
    enter();
    Remote *r = remotes;
    while (r && (r->identity != ref->identity || r->apartment != apartment || !same_name(r->server, ref->server)))
        r = r->next;
    if (r) ++r->refs;
    else {
        r = fresh;
        r->next = remotes;
        remotes = r;
        fresh = NULL;
    }
    leave();
    free(fresh);
    u32 hr = remote_attach(r, ref, iid);
    if (!hr) hr = remote_query(&r->base, iid, out);
    remote_release(&r->base);
    return hr;
}

static u32 create_elsewhere(u32 object, const Guid *iid, void **out);
static u32 API factory_query(RemoteFactory *f, const Guid *iid, void **out) { return remote_query(&f->owner->base, iid, out); }
static u32 API factory_add(RemoteFactory *f) { return remote_add(&f->owner->base); }
static u32 API factory_release(RemoteFactory *f) { return remote_release(&f->owner->base); }
static u32 API factory_create(RemoteFactory *f, void *outer, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u; // CLASS_E_NOAGGREGATION
    if (!iid) return INVALID_ARG;
    if (f->owner->apartment != remote_apartment()) return WRONG_THREAD;
    if (same_name(f->owner->server, own_name)) return create_elsewhere(f->object, iid, out);
    Control c = {.object = f->object, .iid = *iid};
    Reference ref;
    u32 hr = remote_control(f->owner->server, OP_CREATE, &c, &ref);
    return hr >> 31 ? hr : remote_import(&ref, iid, out);
}
static u32 API factory_lock(RemoteFactory *f, int lock) {
    Control c = {.object = f->object, .count = lock != 0};
    Reference ref;
    return remote_control(f->owner->server, OP_LOCK, &c, &ref);
}
static const void *const factory_methods[] = {factory_query, factory_add, factory_release, factory_create, factory_lock};

// ---- Interface pointers in messages
static u32 pack(Object *object, const Guid *iid, int table, uint8_t *data) {
    void *unknown = NULL, *face = NULL;
    Reference ref = {0};
    Packed p = {.iid = *iid, .magic = table ? PACKED_TABLE : PACKED};
    uint16_t token[REMOTE_NAME] = {0};
    u32 hr = remote_open();
    if (!hr) hr = CoCreateGuid(&p.token);
    if (!hr) hr = object->vt->query(object, &remote_unknown, &unknown);
    if (hr >> 31 || !unknown) return hr >> 31 ? hr : NO_IID;
    if (((Object *)unknown)->vt == &remote_methods) {
        // A proxy: the receiver gets a reference to the object itself.
        Remote *r = unknown;
        hr = remote_query(&r->base, iid, &face);
        Control c = {.class = p.token, .count = (u32)table};
        enter();
        Facet *f = hr ? NULL : facet_find(r, iid);
        if (!f && !hr) f = r->facets; // IUnknown, through any interface
        if (f) c.object = f->object;
        leave();
        const int exact = f && equal_id(&f->iid, iid);
        if (!hr && !exact) { // the server has to export IUnknown as well
            Reference more;
            Control ask = {.object = c.object, .iid = *iid};
            hr = remote_control(r->server, OP_QUERY, &ask, &more);
            if (!hr) hr = remote_attach(r, &more, iid);
            if (!hr) c.object = more.object;
        }
        if (!hr) hr = remote_control(r->server, OP_PASS, &c, &ref);
        if (face) ((Object *)face)->vt->release(face);
    } else {
        token_of(&p.token, table, token);
        const int agile = is_agile(object), custom = !agile && !table && custom_put(object, iid, &p.token);
        hr = export_object(object, iid, token, remote_apartment(), agile, custom, &ref);
        if (hr && custom) custom_drop(&p.token);
    }
    ((Object *)unknown)->vt->release(unknown);
    if (hr) return hr;
    p.object = ref.object;
    p.identity = ref.identity;
    __builtin_memcpy(p.server, ref.server, sizeof p.server);
    __builtin_memcpy(data, &p, sizeof p);
    return 0;
}
u32 wxe_com_pack(Object *object, const Guid *iid, uint8_t *data) { return pack(object, iid, 0, data); }
u32 wxe_com_pack_table(Object *object, const Guid *iid, uint8_t *data) { return pack(object, iid, 1, data); }
static u32 packed_read(const uint8_t *data, Packed *p) {
    __builtin_memcpy(p, data, sizeof *p);
    p->server[REMOTE_NAME - 1] = 0;
    for (u32 i = 0; i < 8; ++i)
        if (p->server[i] != L"wxe-com:"[i]) return 0x800706f7u;
    return p->magic == PACKED || p->magic == PACKED_TABLE ? remote_open() : 0x800706f7u;
}
// Gives up the reference of a message without taking the object.
u32 wxe_com_forget(const uint8_t *data) {
    Packed p;
    u32 hr = packed_read(data, &p);
    if (hr) return hr;
    custom_drop(&p.token);
    // OP_RELEASE names its client. The token is one.
    Control c = {.object = p.object, .count = 1};
    token_of(&p.token, p.magic == PACKED_TABLE, c.client);
    uint8_t *reply;
    u32 bytes;
    hr = remote_call(p.server, &control_id, OP_RELEASE, &c, sizeof c, &reply, &bytes);
    if (!hr) wxe_rpc_free(reply);
    return hr;
}
u32 wxe_com_unpack(const uint8_t *data, void **out) {
    Packed p;
    *out = NULL;
    u32 hr = packed_read(data, &p);
    if (hr) return hr;
    const int table = p.magic == PACKED_TABLE;
    if (same_name(p.server, own_name)) { // an object of this process comes home
        const u32 apartment = remote_apartment();
        uint16_t token[REMOTE_NAME] = {0};
        token_of(&p.token, table, token);
        enter();
        Export *e = export_pin(p.object);
        leave();
        if (!e) return GONE;
        CustomTransfer *custom = e->apartment == apartment ? NULL : custom_take(&p.token);
        hr = custom ? custom_finish(custom, &p.iid, out) : 1;
        if (!hr || (custom && e->refused)) {
            export_unpin(e);
            export_drop(p.object, token, 1);
            return hr;
        }
        const int here = (e->apartment == apartment || e->agile) && equal_id(&e->iid, &p.iid);
        if (here) {
            e->iface->vt->add_ref(e->iface);
            *out = e->iface;
        }
        export_unpin(e);
        if (here) {
            if (!table) export_drop(p.object, token, 1);
            custom_drop(&p.token);
            export_collect(apartment);
            return 0;
        }
    }
    Control c = {.object = p.object, .class = p.token, .count = (u32)table};
    Reference ref;
    hr = remote_control(p.server, OP_CLAIM, &c, &ref);
    return hr ? hr : remote_import(&ref, &p.iid, out);
}

// ---- Security of calls. They stay inside this computer and this account,
// and the kernel names the caller, so every level is that of privacy.
static u32 API blanket_query(Blanket *b, const Guid *iid, void **out) { return remote_query(&b->owner->base, iid, out); }
static u32 API blanket_add(Blanket *b) { return remote_add(&b->owner->base); }
static u32 API blanket_release(Blanket *b) { return remote_release(&b->owner->base); }
static u32 API blanket_read(Blanket *b, void *proxy, u32 *service, u32 *authorization, uint16_t **name, u32 *level, u32 *imp,
                            void **identity, u32 *caps) {
    if (!proxy) return INVALID_ARG;
    if (service) *service = 10; // RPC_C_AUTHN_WINNT
    if (authorization) *authorization = 0;
    if (name) *name = NULL;
    if (level) *level = b->authentication;
    if (imp) *imp = b->impersonation;
    if (identity) *identity = NULL;
    if (caps) *caps = b->capabilities;
    return 0;
}
static u32 API blanket_write(Blanket *b, void *proxy, u32 service, u32 authorization, uint16_t *name, u32 level, u32 imp,
                             void *identity, u32 caps) {
    const u32 usual = UINT32_MAX; // RPC_C_AUTHN_DEFAULT and the like
    (void)name; // a default or a proposal, there is one server
    if (!proxy || (level != usual && level > 6) || (imp != usual && imp > 4)) return INVALID_ARG;
    if ((service != usual && service != 0 && service != 9 && service != 10) ||
        (authorization != usual && authorization != 0) || (identity && identity != (void *)(uintptr_t)-1) ||
        (caps != 0x800 && (caps & ~0x63u)))
        return NOT_IMPL; // other packages, other accounts
    if (level != usual && level) b->authentication = level;
    if (imp != usual && imp) b->impersonation = imp;
    if (caps != 0x800) b->capabilities = caps;
    return 0;
}
static u32 API blanket_copy(Blanket *b, void *proxy, void **copy) {
    (void)b; (void)proxy;
    if (copy) *copy = NULL;
    return NOT_IMPL;
}
static const void *const blanket_methods[] = {blanket_query, blanket_add, blanket_release, blanket_read, blanket_write,
                                              blanket_copy};
typedef u32 (API *BlanketRead)(void *, void *, u32 *, u32 *, uint16_t **, u32 *, u32 *, void **, u32 *);
typedef u32 (API *BlanketWrite)(void *, void *, u32, u32, uint16_t *, u32, u32, void *, u32);
typedef u32 (API *BlanketCopy)(void *, void *, void **);
static u32 blanket_of(Object *proxy, Object **face) {
    void *found = NULL;
    if (!proxy) return INVALID_ARG;
    u32 hr = proxy->vt->query(proxy, &client_security_id, &found);
    *face = found;
    return hr >> 31 ? hr : found ? 0 : NO_IID;
}
uint32_t WIN(CoSetProxyBlanket, 32) CoSetProxyBlanket(Object *proxy, u32 service, u32 authorization, uint16_t *name, u32 level,
                                                      u32 imp, void *identity, u32 caps) {
    Object *face;
    u32 hr = blanket_of(proxy, &face);
    if (hr) return hr;
    hr = ((BlanketWrite)((void *const *)face->vt)[4])(face, proxy, service, authorization, name, level, imp, identity, caps);
    face->vt->release(face);
    return hr;
}
uint32_t WIN(CoQueryProxyBlanket, 32) CoQueryProxyBlanket(Object *proxy, u32 *service, u32 *authorization, uint16_t **name,
                                                          u32 *level, u32 *imp, void **identity, u32 *caps) {
    Object *face;
    u32 hr = blanket_of(proxy, &face);
    if (hr) return hr;
    hr = ((BlanketRead)((void *const *)face->vt)[3])(face, proxy, service, authorization, name, level, imp, identity, caps);
    face->vt->release(face);
    return hr;
}
uint32_t WIN(CoCopyProxy, 8) CoCopyProxy(Object *proxy, void **copy) {
    Object *face;
    u32 hr = blanket_of(proxy, &face);
    if (hr) return hr;
    hr = ((BlanketCopy)((void *const *)face->vt)[5])(face, proxy, copy);
    face->vt->release(face);
    return hr;
}
// The call that this thread is running, innermost first. The lock is held.
static Job *call_here(void) {
    Job *j = jobs;
    while (j && (j->state != 1 || j->thread != GetCurrentThreadId())) j = j->next;
    return j;
}
int wxe_com_call_identity(u32 *out) {
    if (!__atomic_load_n(&jobs, __ATOMIC_ACQUIRE)) return 0;
    enter();
    Job *j = call_here();
    const int found = j && j->impersonating;
    if (found) *out = j->packet->principal;
    leave();
    return found;
}
u32 wxe_com_call_level(void) {
    enter();
    Job *j = call_here();
    const u32 level = j && j->level ? j->level : 1;
    leave();
    return level;
}
static u32 call_impersonate(int on) {
    u32 own, hr = 0x80010117u; // RPC_E_CALL_COMPLETE
    const int known = principal(&own);
    enter();
    Job *j = call_here();
    if (j) hr = on && (!known || own != j->packet->principal) ? DENIED : 0;
    if (j && !hr) j->impersonating = on;
    leave();
    return hr;
}
void wxe_com_call_revert(void) { call_impersonate(0); }
uint32_t WIN(CoImpersonateClient, 0) CoImpersonateClient(void) { return call_impersonate(1); }
uint32_t WIN(CoRevertToSelf, 0) CoRevertToSelf(void) { return call_impersonate(0); }
uint32_t WIN(CoQueryClientBlanket, 28) CoQueryClientBlanket(u32 *service, u32 *authorization, uint16_t **name, u32 *level,
                                                            u32 *imp, void **privileges, u32 *caps) {
    enter();
    const int inside = call_here() != NULL;
    leave();
    if (!inside) return 0x80010117u;
    if (privileges) return NOT_IMPL; // the name of the account, see RpcBindingInqAuthClientW
    if (service) *service = 10;
    if (authorization) *authorization = 0;
    if (name) *name = NULL;
    if (level) *level = 6;
    if (imp) *imp = IMP_IMPERSONATE;
    if (caps) *caps = 0;
    return 0;
}
// IServerSecurity acts on the call of the thread that uses it.
static u32 API server_security_query(Object *o, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    const int known = iid && (equal_id(iid, &remote_unknown) || equal_id(iid, &server_security_id));
    *out = known ? o : NULL;
    return known ? 0 : NO_IID;
}
static u32 API server_security_blanket(void *o, u32 *service, u32 *authorization, uint16_t **name, u32 *level, u32 *imp,
                               void **privileges, u32 *caps) {
    (void)o;
    return CoQueryClientBlanket(service, authorization, name, level, imp, privileges, caps);
}
static u32 API server_security_impersonate(void *o) { (void)o; return CoImpersonateClient(); }
static u32 API server_security_revert(void *o) { (void)o; return CoRevertToSelf(); }
static int API server_security_state(void *o) {
    u32 id;
    (void)o;
    return wxe_com_call_identity(&id);
}
uint32_t WIN(CoGetCallContext, 8) CoGetCallContext(const Guid *iid, void **out) {
    static const void *const methods[] = {server_security_query, reply_refs, reply_refs, server_security_blanket, server_security_impersonate,
                                          server_security_revert, server_security_state};
    static const void *const *context = methods;
    if (!out) return BAD_PTR;
    *out = NULL;
    enter();
    const int inside = call_here() != NULL;
    leave();
    return inside ? server_security_query((Object *)&context, iid, out) : 0x80010117u;
}

static u32 remote_get(const Guid *class, const Guid *iid, void **out) {
    if (!equal_id(iid, &remote_unknown) && !equal_id(iid, &remote_factory)) return NO_IID;
    uint16_t name[REMOTE_NAME] = {0};
    endpoint_of(class, name);
    u32 e = bus(BUS_PROBE, name, NULL, NULL);
    if (e == BUS_UNAVAILABLE) return CLASS_NOT_REG;
    if (e) return bus_error(e);
    Control c = {.iid = *iid, .class = *class};
    Reference ref;
    u32 hr = remote_control(name, OP_ACTIVATE, &c, &ref);
    if (hr == bus_error(BUS_UNAVAILABLE)) return CLASS_NOT_REG;
    return hr ? hr : remote_import(&ref, iid, out);
}
static u32 server_get(const Guid *class, const Guid *iid, void **out) {
#ifdef _M_IX86
    // Single-threaded 32-bit servers of Automation objects have their own way.
    u32 hr = local_get(class, iid, out);
    if (hr != (u32)CLASS_NOT_REG) return hr;
#endif
    return remote_get(class, iid, out);
}
// LocalServer32: the command line of a program that registers the class.
// A large program on a busy machine takes its time; Windows waits two minutes.
enum { SERVER_START_MS = 120000 };
static u32 remote_launch(const Guid *class, const Guid *iid, void **out) {
    uint16_t key[64] = L"CLSID\\", line[540];
    if (StringFromGUID2(class->bytes, key + 6, 39) != 39) return INVALID_ARG;
    __builtin_memcpy(key + 44, L"\\LocalServer32", sizeof L"\\LocalServer32");
    long err = class_string(key, NULL, line, 512);
    // A program of the other width can serve as well.
    if (err == 2 || err == 3) err = class_string_in(sizeof(void *) == 8 ? 0x20000 : 0x10000, key, NULL, line, 512);
    if (err == 2 || err == 3) return CLASS_NOT_REG;
    if (err) return activation_error(err);
    u32 n = 0;
    while (line[n]) ++n;
    if (!n) return CLASS_NOT_REG;
    __builtin_memcpy(line + n, L" -Embedding", sizeof L" -Embedding");
    struct { u32 size; uintptr_t more[sizeof(void *) == 8 ? 12 : 16]; } startup = {.size = sizeof(void *) == 8 ? 104 : 68};
    struct { uintptr_t process, thread; u32 ids[2]; } made = {0};
    if (!CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &made)) return activation_error(GetLastError());
    CloseHandle(made.thread);
    u32 start = GetTickCount(), hr;
    for (;;) {
        hr = server_get(class, iid, out);
        if (hr != (u32)CLASS_NOT_REG) break;
        u32 code = 259;
        if (!GetExitCodeProcess(made.process, &code) || code != 259 || GetTickCount() - start >= SERVER_START_MS) {
            hr = 0x80080005u; // CO_E_SERVER_EXEC_FAILURE
            break;
        }
        if (remote_apartment()) wxe_pump_activation();
        Sleep(10);
    }
    CloseHandle(made.process);
    return hr;
}
static u32 remote_class(const Guid *class, const Guid *iid, void **out) {
    u32 hr = server_get(class, iid, out);
    if (hr == (u32)CLASS_NOT_REG) hr = service_class(class, iid, out, server_get);
    return hr == (u32)CLASS_NOT_REG ? remote_launch(class, iid, out) : hr;
}
// An apartment ends: nothing in it can be called any more.
static void remote_leave(u32 apartment) {
    enter();
    for (Export *e = exports; e; e = e->next)
        if (e->apartment == apartment) e->dead = 1;
    for (Job *j = jobs; j; j = j->next)
        if (j->apartment == apartment && !j->state) {
            const u32 worker = j->worker;
            __atomic_store_n(&j->state, 2, __ATOMIC_RELEASE);
            news_tell(worker);
        }
    leave();
    // Calls that already run in the multithreaded apartment end first.
    for (int running = !apartment; running;) {
        running = 0;
        enter();
        for (Job *j = jobs; j; j = j->next)
            running |= !j->apartment && j->thread != GetCurrentThreadId();
        leave();
        if (running) Sleep(1);
    }
    export_collect(apartment);
}
