// SPDX-License-Identifier: MIT
// PE32 single-use STA servers. Only IUnknown identity/lifetime is proxied.
// No server pointer, vtable or method argument enters the client.
static const Guid local_unknown = {{[8]=0xc0,[15]=0x46}};
static const Guid local_factory = {{1,[8]=0xc0,[15]=0x46}};
typedef struct {
    Object base;
    u32 ticket, refs, factory, item;
} LocalProxy;

static u32 local_call(u32 op, u32 arg, u32 result) {
    return wxe_call(0x312, op, arg, result, 0);
}
static u32 API proxy_add(Object *o) {
    return __atomic_add_fetch(&((LocalProxy *)o)->refs, 1, __ATOMIC_RELAXED);
}
static u32 API proxy_release(Object *o) {
    LocalProxy *p = (LocalProxy *)o;
    u32 refs = __atomic_sub_fetch(&p->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        if (p->ticket) local_call(7, p->ticket, 0);
        free(p);
    }
    return refs;
}
// Counts exclude their own DWORD. This protocol carries only value types.
typedef struct { u32 size, operation; Guid iid; } LocalQuery;
typedef struct { u32 size, status; } LocalResult;
enum { LOCAL_QUERY = 1 };
int wxe_pump_activation(void);
static u32 proxy_item_query(LocalProxy *p, const Guid *iid) {
    LocalQuery request = {sizeof(LocalQuery) - 4, LOCAL_QUERY, *iid};
    u32 ticket = p->ticket;
    u32 hr = local_call(13, U(&request), ticket);
    if (hr) return hr;
    // Keep this proxy alive if pumping re-enters the caller.
    proxy_add(&p->base);
    for (unsigned i = 0; i < 5000; ++i) {
        LocalResult reply = {sizeof(LocalResult) - 4, 0};
        hr = local_call(16, U(&reply), ticket);
        if (!hr) {
            // A successful QI by the server alone cannot create a usable
            // interface here. Require a real marshaler for every other IID.
            hr = reply.size != sizeof(LocalResult) - 4 ? 0x8001000f :
                 reply.status >> 31 ? reply.status : 0x80004002;
            proxy_release(&p->base);
            return hr;
        }
        if (hr != 0x8000000a) break;
        wxe_pump_activation();
        Sleep(1);
    }
    local_call(7, ticket, 0);
    proxy_release(&p->base);
    return hr == 0x8000000a ? 0x8001011f : hr;
}
static u32 API proxy_query(Object *o, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return 0x80004002;
    LocalProxy *p = (LocalProxy *)o;
    if (!p->factory && local_call(6, p->ticket, 0) >> 31)
        return 0x800401fd; // CO_E_OBJNOTCONNECTED
    if (!equal_id(iid, &local_unknown) && !(p->factory && equal_id(iid, &local_factory)))
        return p->item ? proxy_item_query(p, iid) : 0x80004002;
    proxy_add(o);
    *out = o;
    return 0;
}
static u32 proxy_wait(LocalProxy *p, void **out) {
    u32 hr = 0x8000000a;
    for (unsigned i = 0; i < 5000; ++i) {
        hr = local_call(6, p->ticket, 0);
        if (hr != 0x8000000a) break;
        wxe_pump_activation();
        Sleep(1);
    }
    if (hr >> 31) {
        proxy_release(&p->base);
        return hr == 0x8000000a ? 0x8001011f : hr;
    }
    *out = p;
    return hr;
}

static u32 API proxy_create(Object *factory, void *outer, const Guid *iid, void **out) {
    static const Vtable vt = {proxy_query, proxy_add, proxy_release, NULL};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110;
    if (!iid || !equal_id(iid, &local_unknown)) return NOT_IMPL;
    LocalProxy *p = malloc(sizeof *p);
    if (!p) return 0x8007000e;
    u32 ticket = __atomic_exchange_n(&((LocalProxy *)factory)->ticket, 0, __ATOMIC_ACQ_REL);
    if (!ticket) {
        free(p);
        return CLASS_NOT_REG;
    }
    *p = (LocalProxy){{&vt}, ticket, 1, 0, 0};
    u32 hr = local_call(8, ticket, 0);
    if (hr) {
        proxy_release(&p->base);
        return hr;
    }
    return proxy_wait(p, out);
}

static u32 API proxy_lock(Object *obj, int lock) {
    (void)obj;
    (void)lock;
    return NOT_IMPL;
}
static u32 local_get(const Guid *cls, const Guid *iid, void **out) {
    static const struct {
        Vtable base;
        u32 (API *lock)(Object *, int);
    } vt = {{proxy_query, proxy_add, proxy_release, proxy_create}, proxy_lock};
    if (!equal_id(iid, &local_factory) && !equal_id(iid, &local_unknown)) return NOT_IMPL;
    LocalProxy *p = malloc(sizeof *p);
    if (!p) return 0x8007000e;
    u32 ticket = local_call(2, U(cls), 0);
    if (!ticket || ticket >> 31) {
        free(p);
        return ticket ? ticket : CLASS_NOT_REG;
    }
    *p = (LocalProxy){{&vt.base}, ticket, 1, 1, 0};
    *out = p;
    return 0;
}

static u32 local_count, rot_count;
static int rot_pump(u32 apt, u32 owner);
static void local_clear(Registration *r) {
    enter();
    u32 ticket = r->ticket;
    Object *obj = r->instance;
    r->ticket = 0;
    r->instance = NULL;
    __atomic_sub_fetch(&local_count, 1, __ATOMIC_RELAXED);
    leave();
    local_call(5, ticket, 0);
    if (obj) obj->vt->release(obj);
}

// Called on the registering STA. Pin the slot across arbitrary callbacks,
// including a reentrant revoke or an apartment shutdown during CreateInstance.
int wxe_pump_activation(void) {
    int handled = 0;
    if (!__atomic_load_n(&local_count, __ATOMIC_RELAXED) &&
        !__atomic_load_n(&rot_count, __ATOMIC_RELAXED)) return 0;
    u32 apt, owner;
    if (caller(&apt, &owner) || !apt) return 0;
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r) {
        enter();
        if (!r->ticket || r->readers || r->owner != owner || r->apartment != apt) {
            leave();
            continue;
        }
        ++r->readers;
        leave();
        u32 action = local_call(3, r->ticket, 0);
        if (action == 1 || action == 2) handled = 1;
        if (action == 1) {
            Object *factory = NULL;
            u32 hr = r->object->vt->query(r->object, &local_factory, (void **)&factory);
            if (!(hr >> 31) && factory) {
                hr = factory->vt->create(factory, NULL, &local_unknown, (void **)&r->instance);
                factory->vt->release(factory);
            }
            if (!(hr >> 31) && !r->instance) hr = 0x80004002;
            if (local_call(4, r->ticket, hr)) action = 2;
        }
        enter();
        if (!r->cookie || action == 2) {
            leave();
            local_clear(r);
            enter();
        }
        --r->readers;
        Object *drop = detach(r);
        leave();
        if (drop) drop->vt->release(drop);
    }
    if (__atomic_load_n(&rot_count, __ATOMIC_RELAXED))
        handled |= rot_pump(apt, owner);
    return handled;
}
