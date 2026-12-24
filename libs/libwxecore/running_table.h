// SPDX-License-Identifier: MIT
// Apartment-local COM objects and cross-process STA item/file moniker lookups.
// The owner executes all callbacks. Only canonical names, tickets and
// status codes cross the broker boundary.
#ifdef _M_IX86
void API GetSystemTimeAsFileTime(int64_t *);
#else
__declspec(dllimport) void GetSystemTimeAsFileTime(int64_t *);
__declspec(dllimport) u32 WxeActivation(u32, uintptr_t, u32);
static const Guid local_unknown = {{[8]=0xc0,[15]=0x46}};
static u32 rot_count;
static u32 local_call(u32 op, uintptr_t arg, u32 result) {
    return WxeActivation(op, arg, result);
}
#include "automation_lookup.h"
#include "automation_server.h"
#endif
typedef struct {
    const void *const *vt;
    uint32_t refs;
} RunningTable;
typedef struct {
    Registration reg;
    LocalMoniker *name;
    int64_t changed;
    uint32_t publication, weak;
} RunningEntry;
static RunningEntry running[MAX_CLASSES];
static uint32_t running_sequence;
static const void *const running_methods[10];
static RunningTable table = {running_methods, 1};

static uint32_t API rot_add(RunningTable *t) {
    return __atomic_add_fetch(&t->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API rot_release(RunningTable *t) {
    return __atomic_sub_fetch(&t->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API rot_query(RunningTable *t, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    Guid id = {{0,0,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    if (iid->bytes[0] == 0x10) id.bytes[0] = 0x10;
    if (!equal_id(iid, &id)) return 0x80004002u;
    *out = t;
    rot_add(t);
    return 0;
}
static RunningEntry *rot_find(uint32_t apt, uint32_t owner, LocalMoniker *name, uint32_t cookie) {
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        RunningEntry *e = running + i;
        if (e->reg.cookie && e->reg.apartment == apt && e->reg.owner == owner &&
            (name ? !mk_equal(e->name, name) : e->reg.cookie == cookie))
            return e;
    }
    return NULL;
}
// Use the same comparison key as mk_equal. Never truncate a name or
// identify an object by a hash. Unsupported names stay apartment-local.
static int rot_shareable(LocalMoniker *name) {
    if (name->vt != mk_methods || name->len <= name->prefix) return 0;
    u32 n = name->len - name->prefix;
    return (name->kind == MK_ITEM && n <= 256) || (name->kind == MK_FILE && n <= 255);
}
static u32 rot_key(LocalMoniker *name, u32 op) {
    if (!rot_shareable(name)) return op == 11 ? 1 : 0x800401e3;
    // The broker compares counted bytes. A NUL cannot occur in a moniker
    // string, so prefix file keys with it and keep existing item keys intact.
    uint16_t key[256];
    u32 n = 0;
    if (name->kind == MK_FILE) key[n++] = 0;
    for (u32 i = name->prefix; i < name->len; ++i)
        key[n++] = mk_unit(name, i);
    return local_call(op, (uintptr_t)key, n * 2);
}

#ifdef _M_IX86
static u32 rot_remote(LocalMoniker *name, Object **out) {
    static const Vtable vt = {proxy_query, proxy_add, proxy_release, NULL};
    u32 ticket = rot_key(name, 10);
    if (!ticket || ticket >> 31) return ticket ? ticket : 0x800401e3;
    LocalProxy *p = malloc(sizeof *p);
    if (!p) {
        local_call(7, ticket, 0);
        return 0x8007000e;
    }
    *p = (LocalProxy){{&vt}, ticket, 1, 0, NULL, {{0}}};
    return proxy_wait(p, (void **)out);
}

#endif

// References acquired by a client outlive revocation of the name. Keep
// each in its original STA until final proxy Release or client exit.
typedef struct {
    u32 ticket, apt, owner;
    Object *obj;
    AutomationServer *automation;
} RotLease;
static RotLease leases[MAX_CLASSES];

// A weak ROT registration still owns an IUnknown reference. Drop it when
// the last WXE-marshaled connection goes away. Direct server-internal
// Release calls are not observable; without a client the server must
// Revoke, disconnect or leave its apartment. See IRunningObjectTable::Register.
enum RotReason { ROT_LAST_CLIENT, ROT_DISCONNECT, ROT_SHUTDOWN };
#ifdef _WIN64
static void rot_unbind(AutomationServer *server);
#endif
static void rot_cleanup(u32 apt, u32 owner, Object *id, enum RotReason reason) {
    AutomationServer *unbind[MAX_CLASSES];
    unsigned nu = 0;
    Object *release[2 * MAX_CLASSES];
    LocalMoniker *names[MAX_CLASSES];
    u32 tickets[2 * MAX_CLASSES];
    unsigned nr = 0, nn = 0, nt = 0;
    enter();
    for (RotLease *l = leases; l < leases + MAX_CLASSES; ++l) {
        if (!l->ticket || l->apt != apt ||
            (reason != ROT_SHUTDOWN && (l->owner != owner || l->obj != id))) continue;
        if (reason == ROT_LAST_CLIENT) {
            leave();
            return;
        }
        if (l->automation) unbind[nu++] = l->automation;
        release[nr++] = l->obj;
        tickets[nt++] = l->ticket;
        *l = (RotLease){0};
    }
    for (RunningEntry *e = running; e < running + MAX_CLASSES; ++e) {
        Registration *r = &e->reg;
        if (!r->cookie || r->apartment != apt ||
            (reason != ROT_SHUTDOWN && (r->owner != owner || r->object != id)) ||
            (reason == ROT_LAST_CLIENT && !e->weak)) continue;
        if (e->publication) tickets[nt++] = e->publication;
        names[nn++] = e->name;
        e->publication = r->cookie = 0;
        e->name = NULL;
        Object *drop = detach(r);
        if (drop) release[nr++] = drop;
    }
    __atomic_sub_fetch(&rot_count, nt, __ATOMIC_RELAXED);
    leave();
    // Invalidate all names before the first Release can call back into COM.
    while (nt) local_call(5, tickets[--nt], 0);
    while (nu) rot_unbind(unbind[--nu]);
    while (nn) mk_release(names[--nn]);
    while (nr) {
        Object *o = release[--nr];
        o->vt->release(o);
    }
}

// The lease owns the queried interface until the last proxy release.
// Hold an extra object reference around calls that can re-enter COM.
static void rot_unbind(AutomationServer *server) {
    if (!server) return;
    Object *obj = server->obj;
    free(server);
    obj->vt->release(obj);
}
static u32 rot_query_interface(RotLease held, RotLease *current, const Guid *iid, LocalResult *reply) {
    AutomationServer *server = held.automation;
    if (server && !equal_id(iid, &server->iid)) return LOCAL_NO_IID;
    if (!server) {
        Object *result = NULL;
        held.obj->vt->add_ref(held.obj);
        u32 hr = held.obj->vt->query(held.obj, iid, (void **)&result);
        held.obj->vt->release(held.obj);
        if (hr >> 31) return hr;
        if (!result) return LOCAL_NO_IID;
        server = malloc(sizeof(*server));
        if (!server || (!late_shape(&server->shape, iid) &&
                        !wxe_abi_lookup(&server->shape, iid, 1))) {
            hr = server ? LOCAL_NO_IID : 0x8007000e;
            free(server);
            result->vt->release(result);
            return hr;
        }
        server->iid = *iid;
        server->obj = result;
        // A reentrant disconnect may have retired or replaced this lease.
        enter();
        int bound = current->ticket == held.ticket && !current->automation;
        if (bound) current->automation = server;
        leave();
        if (!bound) {
            rot_unbind(server);
            return 0x80010108;
        }
    }
    u32 bytes = shape_bytes(&server->shape);
    for (u32 i = 0; i < bytes; ++i)
        reply->payload[i] = ((const u8 *)&server->shape)[i];
    reply->size += bytes;
    return 0;
}
#ifdef _M_IX86
static RotLease class_clients[MAX_CLASSES];
#include "automation_callback.h"
#endif
static u32 rot_invoke(AutomationServer *server, LocalQuery *req, LocalResult *reply, u32 parent) {
    if (!server || !equal_id(&req->iid, &server->iid)) return LOCAL_NO_IID;
    u32 bytes = req->size + 4 - sizeof(*req);
    if (bytes < 8) return INVALID_ARG;
    const WxeMethod *method = wxe_abi_method(&server->shape, req->payload[0]);
    if (!method) return INVALID_ARG;
    WxeMethod signature = *method;
#ifdef _M_IX86
    CallbackRef ref = {0};
    AutomationProxy *callback = NULL;
    if (req->operation == LOCAL_CALLBACK) {
        if (bytes < 8 + sizeof ref) return INVALID_ARG;
        bytes -= sizeof ref;
        __builtin_memcpy(&ref, req->payload + bytes, sizeof ref);
    }
#else
    (void)parent;
#endif
    WxeDecodedArgs args;
    u32 hr = wxe_wire_decode_request(&signature, req->payload, bytes, &args);
    if (hr) return hr;
    Object *obj = server->obj;
    obj->vt->add_ref(obj);
#ifdef _M_IX86
    if (req->operation == LOCAL_CALLBACK) {
        hr = accept_callback(parent, &req->iid, &signature, ref, &callback);
        if (hr) {
            obj->vt->release(obj);
            wxe_wire_free(&args);
            return hr;
        }
        args.args[ref.index] = (uintptr_t)callback;
    }
#endif
    u32 status = automation_invoke(obj, &signature, args.args);
#ifdef _M_IX86
    if (callback) automation_release(callback);
#endif
    obj->vt->release(obj);
    bytes = LOCAL_CAP - 4;
    hr = wxe_wire_encode_reply(&signature, &args, status, reply->payload, &bytes);
    wxe_wire_free(&args);
    if (!hr) reply->size += bytes;
    return hr;
}

// Poll with a small buffer on the owner STA, outside the COM lock. A short
// buffer leaves the request queued. Allocate only when a call is waiting.
static u32 dispatch_automation_request(RotLease held, RotLease *current) {
    LocalQuery small = {.size = sizeof(LocalQuery)-4};
    LocalQuery *req = &small;
    u32 hr = local_call(14, (uintptr_t)req, held.ticket);
    if (hr == 0x8000000a) return 0;
    if (hr == 0x8007007a) {
        req = malloc(LOCAL_CAP + 4);
        if (!req) return 2;
        req->size = LOCAL_CAP;
        hr = local_call(14, (uintptr_t)req, held.ticket);
    }
    LocalResult *reply = hr ? NULL : malloc(LOCAL_CAP + 4);
    if (reply) {
        reply->size = 4;
        reply->status = INVALID_ARG;
        if (req->size == sizeof(LocalQuery)-4 && req->operation == LOCAL_QUERY)
            reply->status = rot_query_interface(held, current, &req->iid, reply);
        else if (req->size > sizeof(LocalQuery)-4 &&
                 (req->operation == LOCAL_NAMES || req->operation == LOCAL_DISPATCH))
            reply->status = late_serve(held.automation, req, reply);
        else if (req->size > sizeof(LocalQuery)-4 && (req->operation == LOCAL_INVOKE
#ifdef _M_IX86
                 || req->operation == LOCAL_CALLBACK
#endif
                 ))
            reply->status = rot_invoke(held.automation, req, reply, held.ticket);
        hr = local_call(15, (uintptr_t)reply, held.ticket);
        free(reply);
    } else hr = 0x8007000e;
    if (req != &small) free(req);
    return hr ? 2 : 1;
}

#ifdef _M_IX86
static u32 class_dispatch(Registration *r) {
    // The pinned registration cannot be detached or reused during a callback.
    // Preserve a new binding even on reply failure so local_clear releases it.
    AutomationServer **binding = &class_bindings[r - classes];
    RotLease lease = {r->ticket, r->apartment, r->owner, r->instance, *binding};
    u32 action = dispatch_automation_request(lease, &lease);
    *binding = lease.automation;
    return action;
}

// Each successful multiple-use activation owns a separate identity and
// Automation binding. Revoking the factory only stops new activations.

static u32 class_accept(Registration *r) {
    u32 ticket = local_call(12, r->ticket, 0);
    if (!ticket) return 0;
    if (ticket >> 31) return 2;
    Object *obj = NULL;
    u32 hr = class_create(r, &obj);
    RotLease *slot = NULL;
    enter();
    if (!hr && !r->cookie) hr = 0x80010108;
    if (!hr) {
        slot = class_clients;
        while (slot != class_clients + MAX_CLASSES && slot->ticket) ++slot;
        if (slot == class_clients + MAX_CLASSES) hr = 0x8007000e;
        else {
            *slot = (RotLease){ticket, r->apartment, r->owner, obj, NULL};
            __atomic_add_fetch(&class_client_count, 1, __ATOMIC_RELAXED);
        }
    }
    leave();
    if (local_call(4, ticket, hr)) {
        // The client may have left while CreateInstance was in progress.
        if (!hr) {
            enter();
            *slot = (RotLease){0};
            __atomic_sub_fetch(&class_client_count, 1, __ATOMIC_RELAXED);
            leave();
        }
        local_call(5, ticket, 0);
    } else if (!hr) obj = NULL;
    if (obj) obj->vt->release(obj);
    return 1;
}

static void class_leave(u32 apt) {
    RotLease retired[MAX_CLASSES];
    unsigned n = 0;
    enter();
    for (RotLease *l = class_clients; l < class_clients + MAX_CLASSES; ++l) {
        if (!l->ticket || l->apt != apt) continue;
        retired[n++] = *l;
        *l = (RotLease){0};
    }
    __atomic_sub_fetch(&class_client_count, n, __ATOMIC_RELAXED);
    leave();
    for (unsigned i = 0; i < n; ++i) local_call(5, retired[i].ticket, 0);
    for (unsigned i = 0; i < n; ++i) {
        rot_unbind(retired[i].automation);
        retired[i].obj->vt->release(retired[i].obj);
    }
}
#endif

static int pump_clients(RotLease *clients, u32 *count, u32 apt, u32 owner) {
    int handled = 0;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        RotLease held = clients[i];
        if (!held.ticket || held.apt != apt || held.owner != owner) continue;
        leave();
        u32 action = dispatch_automation_request(held, &clients[i]);
        if (action) handled = 1;
        enter();
        if (action != 2 || clients[i].ticket != held.ticket) continue;
        // Dispatch can bind an interface before a failed reply. Release the
        // current lease, including that newly acquired reference.
        held = clients[i];
        clients[i] = (RotLease){0};
        __atomic_sub_fetch(count, 1, __ATOMIC_RELAXED);
        leave();
        local_call(5, held.ticket, 0);
        if (clients == leases) rot_cleanup(apt, owner, held.obj, ROT_LAST_CLIENT);
        rot_unbind(held.automation);
        held.obj->vt->release(held.obj);
        handled = 1;
        enter();
    }
    leave();
    return handled;
}
#ifdef _M_IX86
static int class_pump_clients(u32 apt, u32 owner) {
    return pump_clients(class_clients, &class_client_count, apt, owner);
}
#endif
static int rot_pump(u32 apt, u32 owner) {
    int handled = pump_clients(leases, &rot_count, apt, owner);
    enter();
    for (RunningEntry *e = running; e < running + MAX_CLASSES; ++e) {
        u32 pub = e->publication;
        if (!pub || e->reg.readers || e->reg.apartment != apt || e->reg.owner != owner) continue;
        ++e->reg.readers;
        Object *obj = e->reg.object;
        leave();
        u32 ticket = local_call(12, pub, 0);
        Object *identity = NULL;
        u32 hr = 0;
        if (ticket && !(ticket >> 31)) {
            handled = 1;
            hr = outside_calls();
            if (!hr) hr = obj->vt->query(obj, &local_unknown, (void **)&identity);
            if (!(hr >> 31) && (hr || !identity)) hr = 0x80004002;
        } else ticket = 0;
        enter();
        --e->reg.readers;
        if (!e->reg.cookie) hr = 0x800401e3;
        Object *drop = detach(&e->reg);
        if (ticket && !hr) {
            RotLease *slot = leases;
            while (slot != leases + MAX_CLASSES && slot->ticket) ++slot;
            if (slot == leases + MAX_CLASSES) hr = 0x8007000e;
            else {
                *slot = (RotLease){ticket, apt, owner, identity, NULL};
                __atomic_add_fetch(&rot_count, 1, __ATOMIC_RELAXED);
                identity = NULL;
            }
        }
        leave();
        if (ticket && local_call(4, ticket, hr) && hr) local_call(5, ticket, 0);
        if (drop) drop->vt->release(drop);
        if (identity) identity->vt->release(identity);
        enter();
    }
    leave();
    return handled;
}

#ifdef _WIN64
int wxe_pump_activation(void) {
    int served = context_pump() | marshal_pump() | remote_pump();
    if (!__atomic_load_n(&rot_count, __ATOMIC_RELAXED)) return served;
    u32 apt, owner;
    if (caller(&apt, &owner) || !apt) return served;
    return rot_pump(apt, owner) | served;
}
#endif

static uint32_t API rot_register(RunningTable *t, uint32_t flags, Object *obj,
                                 LocalMoniker *name, uint32_t *cookie) {
    (void)t;
    if (!cookie) return BAD_PTR;
    *cookie = 0;
    if (!obj || !name || (flags & ~3u)) return INVALID_ARG;
    if (flags & 2) return DENIED;
    if (name->vt != mk_methods) return NOT_IMPL;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    int64_t now;
    GetSystemTimeAsFileTime(&now);
    int publish = 0;
    if (apt && rot_shareable(name)) {
        Object *identity = NULL;
        hr = obj->vt->query(obj, &local_unknown, (void **)&identity);
        if (!hr && identity) {
            obj = identity;
            publish = 1;
        } else if (hr != 0x80004002) return hr ? hr : 0x80004002;
    }
    // Preserve local strong references for objects without canonical IUnknown.
    if (!publish)
    {
        // Without clients in other processes nothing ends a weak entry but its
        // revocation. Programs enter their application object this way, with
        // a class moniker, before they register the class itself.
        if (!(flags & 1) && rot_shareable(name)) return NOT_IMPL;
        obj->vt->add_ref(obj);
    }
    mk_add(name);
    u32 publication = publish ? rot_key(name, 9) : 0;
    if (publication >> 31) publication = 0;
    if (publish && !publication && !(flags & 1)) {
        mk_release(name);
        obj->vt->release(obj);
        return NOT_IMPL;
    }
    enter();
    int duplicate = rot_find(apt, owner, name, 0) != NULL;
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        RunningEntry *e = running + i;
        if (e->reg.object || running_sequence == UINT32_MAX) continue;
        *cookie = ++running_sequence;
        *e = (RunningEntry){.reg = {.object = obj, .owner = owner, .apartment = apt, .cookie = *cookie},
                            .name = name, .changed = now};
        e->weak = !(flags & 1);
        if ((e->publication = publication))
            __atomic_add_fetch(&rot_count, 1, __ATOMIC_RELAXED);
        break;
    }
    leave();
    if (!*cookie && publication) local_call(5, publication, 0);
    if (*cookie) return duplicate ? 0x401e7 : 0;
    mk_release(name);
    obj->vt->release(obj);
    return 0x8007000eu;
}
// A GetObject reader may be in an application AddRef during revocation.
// The last reader takes ownership of the table's outstanding reference.
static void rot_detach(RunningEntry *e) {
    LocalMoniker *name = e->name;
    u32 pub = e->publication;
    e->publication = 0;
    if (pub) __atomic_sub_fetch(&rot_count, 1, __ATOMIC_RELAXED);
    e->name = NULL;
    e->reg.cookie = 0;
    Object *obj = detach(&e->reg);
    leave();
    if (pub) local_call(5, pub, 0);
    mk_release(name);
    if (obj) obj->vt->release(obj);
}
static void rot_leave(uint32_t apt) {
    rot_cleanup(apt, 0, NULL, ROT_SHUTDOWN);
}
static uint32_t API rot_revoke(RunningTable *t, uint32_t cookie) {
    (void)t;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    RunningEntry *e = rot_find(apt, owner, NULL, cookie);
    if (e) rot_detach(e);
    else leave();
    return e ? 0 : INVALID_ARG;
}
static uint32_t API rot_running(RunningTable *t, LocalMoniker *name) {
    (void)t;
    if (!name) return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    RunningEntry *e = rot_find(apt, owner, name, 0);
    leave();
#ifdef _M_IX86
    if (!e && apt) return rot_key(name, 11);
#endif
    return e ? 0 : 1;
}
static uint32_t API rot_get(RunningTable *t, LocalMoniker *name, Object **out) {
    (void)t;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!name) return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    RunningEntry *e = rot_find(apt, owner, name, 0);
    if (!e) {
        leave();
#ifdef _M_IX86
        if (apt) return rot_remote(name, out);
#endif
        return 0x800401e3u; // MK_E_UNAVAILABLE
    }
    ++e->reg.readers;
    Object *obj = e->reg.object;
    leave();
    obj->vt->add_ref(obj);
    *out = obj;
    enter();
    --e->reg.readers;
    Object *last = detach(&e->reg);
    leave();
    if (last) last->vt->release(last);
    return 0;
}
static uint32_t API rot_note(RunningTable *t, uint32_t cookie, const void *time) {
    (void)t;
    if (!time) return BAD_PTR;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    RunningEntry *e = rot_find(apt, owner, NULL, cookie);
    if (e) __builtin_memcpy(&e->changed, time, 8);
    leave();
    return e ? 0 : INVALID_ARG;
}
static uint32_t API rot_time(RunningTable *t, LocalMoniker *name, void *time) {
    (void)t;
    if (!time) return BAD_PTR;
    if (!name) return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    RunningEntry *e = rot_find(apt, owner, name, 0);
    if (e) __builtin_memcpy(time, &e->changed, 8);
    leave();
    return e ? 0 : 0x800401e3u;
}
static uint32_t API rot_enum(RunningTable *t, void **out) {
    (void)t;
    if (!out) return BAD_PTR;
    *out = NULL;
    return NOT_IMPL;
}
static const void *const running_methods[10] = {
    rot_query, rot_add, rot_release, rot_register, rot_revoke,
    rot_running, rot_get, rot_note, rot_time, rot_enum
};
uint32_t WIN(GetRunningObjectTable, 8) GetRunningObjectTable(uint32_t reserved, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (reserved) return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    *out = &table;
    rot_add(&table);
    return 0;
}

// Only identifiers exported through the STA item broker have a
// disconnect path here. Custom marshaling and remote activation are separate.
uint32_t WIN(CoDisconnectObject, 8) CoDisconnectObject(Object *obj, uint32_t reserved) {
    if (!obj || reserved) return INVALID_ARG;
    u32 apt, owner, hr = caller(&apt, &owner);
    if (hr || !apt) return hr ? hr : NOT_IMPL;
    Object *id = NULL;
    hr = obj->vt->query(obj, &local_unknown, (void **)&id);
    if (hr || !id) return hr ? hr : 0x80004002;
    int exported = 0;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = &running[i].reg;
        RotLease *l = &leases[i];
        if ((r->cookie && r->owner == owner && r->apartment == apt && r->object == id) ||
            (l->ticket && l->owner == owner && l->apt == apt && l->obj == id)) {
            exported = 1;
            break;
        }
    }
    leave();
    if (exported) rot_cleanup(apt, owner, id, ROT_DISCONNECT);
    id->vt->release(id);
    return exported ? 0 : NOT_IMPL;
}
