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
    OP_ACTIVATE = 1, OP_QUERY, OP_CREATE, OP_LOCK, OP_RELEASE,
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
typedef struct { u32 object, status; } CallHeader; // before the NDR data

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
    if (p) return 0;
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
    if (!hr) hr = CoGetClassObject(&class, INPROC_SERVER, NULL, &proxy_factory_id, &found);
    *out = found;
    return hr ? hr : found ? 0 : NO_PROXY;
}

// ---- Server: exported interfaces
typedef struct Holder { struct Holder *next; u32 refs, locks; uint16_t client[REMOTE_NAME]; } Holder;
typedef struct Export {
    struct Export *next;
    u32 id, identity, apartment, busy, dead;
    u32 unlock; // LockServer calls that ended clients never took back
    Object *unknown, *iface, *stub;
    Guid iid;
    Holder *holders;
} Export;
static Export *exports;
static u32 export_sequence;

static void export_free(Export *e) {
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
        while (*at && ((*at)->apartment != apartment || (*at)->busy || (*at)->unlock || ((*at)->holders && !(*at)->dead))) at = &(*at)->next;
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
    *h = (Holder){e->holders, 1, 0, {0}};
    __builtin_memcpy(h->client, client, sizeof h->client);
    e->holders = h;
    return 1;
}
static u32 export_object(Object *object, const Guid *iid, const uint16_t *client, u32 apartment, Reference *out) {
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
    }
    Export *e = hr >> 31 ? NULL : malloc(sizeof *e);
    if (!e) {
        if (stub) ((Object *)stub)->vt->release(stub);
        ((Object *)iface)->vt->release(iface);
        if (unknown) ((Object *)unknown)->vt->release(unknown);
        return hr >> 31 ? hr : NO_MEMORY;
    }
    *e = (Export){.apartment = apartment, .unknown = unknown, .iface = iface, .stub = stub, .iid = *iid};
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
    enter();
    for (Export *e = exports; e; e = e->next) {
        if (e->id != id) continue;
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
}
// A client that ended without releasing leaves its endpoint closed.
static void export_sweep(void) {
    for (u32 skip = 0;; ++skip) {
        uint16_t name[REMOTE_NAME];
        u32 n = 0, id = 0;
        enter();
        for (Export *e = exports; e && !id; e = e->next)
            for (Holder *h = e->holders; h && !id; h = h->next)
                if (n++ == skip) {
                    id = e->id;
                    __builtin_memcpy(name, h->client, sizeof name);
                }
        leave();
        if (!id) break;
        if (bus(BUS_PROBE, name, NULL, NULL) == BUS_UNAVAILABLE) {
            export_drop(id, name, UINT32_MAX);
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
    u32 thread, answered;       // that runs a call for the multithreaded apartment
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
        Registration *r = class_find(&c->class);
        if (r && r->apartment == apartment) {
            ++r->readers;
            r->claimed = !(r->mode & (MULTIPLEUSE | MULTI_SEPARATE));
        } else r = NULL;
        leave();
        if (!r) return CLASS_NOT_REG;
        hr = export_object(r->object, &c->iid, c->client, apartment, out);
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
    enter();
    Export *e = export_pin(c->object);
    leave();
    if (!e) return GONE;
    if (op == OP_QUERY) {
        hr = export_object(e->unknown, &c->iid, c->client, apartment, out);
    } else if (!equal_id(&e->iid, &remote_factory)) {
        hr = NO_IID;
    } else if (op == OP_CREATE) {
        void *made = NULL;
        hr = e->iface->vt->create(e->iface, NULL, &c->iid, &made);
        if (!(hr >> 31) && !made) hr = NO_IID;
        if (!(hr >> 31)) {
            u32 passed = export_object(made, &c->iid, c->client, apartment, out);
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
        if (j) j->state = 1;
        leave();
        if (!j) break;
        job_run(j);
        job_reply(j, 0);
        __atomic_store_n(&j->state, 2, __ATOMIC_RELEASE);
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
    } else {
        Export *e = exports;
        while (e && (e->id != id || e->dead)) e = e->next;
        if (e) j->apartment = e->apartment;
        else hr = GONE;
    }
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
        } else while (__atomic_load_n(&j.state, __ATOMIC_ACQUIRE) != 2) Sleep(1);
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
        u32 e = bus(BUS_NEXT, NULL, &p, data);
        if (e == BUS_PENDING) {
            if (GetTickCount() - swept > 2000) {
                export_sweep();
                swept = GetTickCount();
            }
            Sleep(1);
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
static void remote_withdraw(const Guid *class) {
    uint16_t name[REMOTE_NAME] = {0};
    int left = 0;
    enter();
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r)
        left |= r->object && r->cookie && r->published && equal_id(&r->id, class);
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
    for (u32 turn = 0;; ++turn) {
        e = bus(BUS_RECEIVE, (void *)(uintptr_t)p.id, &p, out);
        if (e != BUS_PENDING) break;
        if (serve) wxe_pump_activation(); // the server may call back
        Sleep(turn >= 64);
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
struct Remote { // the identity of an object in another process
    Object base;
    Remote *next;
    u32 refs, apartment, identity;
    uint16_t server[REMOTE_NAME];
    Facet *facets;
    RemoteFactory factory;
};
static Remote *remotes;
static u32 remote_apartment(void) {
    int type, qualifier;
    return CoGetApartmentType(&type, &qualifier) || type == 1 ? 0 : GetCurrentThreadId();
}

typedef struct { const void *const *vt; u32 refs, object, apartment; Guid iid; uint16_t server[REMOTE_NAME]; } CallChannel;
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
    *head = (CallHeader){c->object, 0};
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
                *c = (CallChannel){call_methods, 1, ref->object, r->apartment, *iid, {0}};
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
    return hr;
}
static u32 API remote_query(Object *o, const Guid *iid, void **out) {
    // About the proxy itself, not about the object behind it
    static const Guid marshal = {{3, [8] = 0xc0, [15] = 0x46}},
                      agile = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
    Remote *r = (Remote *)o;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || equal_id(iid, &marshal) || equal_id(iid, &agile)) return NO_IID;
    if (r->apartment != remote_apartment()) return WRONG_THREAD;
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

static const void *const factory_methods[];
static u32 remote_import(const Reference *ref, const Guid *iid, void **out) {
    u32 apartment = remote_apartment();
    Remote *fresh = malloc(sizeof *fresh);
    if (!fresh) return NO_MEMORY;
    *fresh = (Remote){.base = {&remote_methods}, .refs = 1, .apartment = apartment, .identity = ref->identity};
    fresh->factory = (RemoteFactory){factory_methods, fresh, 0};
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

static u32 API factory_query(RemoteFactory *f, const Guid *iid, void **out) { return remote_query(&f->owner->base, iid, out); }
static u32 API factory_add(RemoteFactory *f) { return remote_add(&f->owner->base); }
static u32 API factory_release(RemoteFactory *f) { return remote_release(&f->owner->base); }
static u32 API factory_create(RemoteFactory *f, void *outer, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u; // CLASS_E_NOAGGREGATION
    if (!iid) return INVALID_ARG;
    if (f->owner->apartment != remote_apartment()) return WRONG_THREAD;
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
static u32 remote_launch(const Guid *class, const Guid *iid, void **out) {
    uint16_t key[64] = L"CLSID\\", line[540];
    if (StringFromGUID2(class->bytes, key + 6, 39) != 39) return INVALID_ARG;
    __builtin_memcpy(key + 44, L"\\LocalServer32", sizeof L"\\LocalServer32");
    long err = class_string(key, NULL, line, 512);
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
        if (!GetExitCodeProcess(made.process, &code) || code != 259 || GetTickCount() - start >= 30000) {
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
        if (j->apartment == apartment && !j->state) j->state = 2;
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
