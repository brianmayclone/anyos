// SPDX-License-Identifier: MIT
// PE32 STA class servers and ROT items share checked Automation calls.
// No server pointer or vtable enters the client.
static const Guid local_unknown = {{[8]=0xc0,[15]=0x46}};
static const Guid local_factory = {{1,[8]=0xc0,[15]=0x46}};
typedef struct {
    Object base;
    u32 ticket, refs, factory;
    void *automation;
    Guid class; // of a factory
} LocalProxy;
static u32 remote_get(const Guid *, const Guid *, void **);
uint32_t API CoGetPSClsid(const Guid *, Guid *);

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
        free(p->automation);
        free(p);
    }
    return refs;
}
static u32 API proxy_query(Object *o, const Guid *iid, void **out);
#include "automation_lookup.h"
#include "automation_proxy.h"

static u32 API proxy_query(Object *o, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return 0x80004002;
    LocalProxy *p = (LocalProxy *)o;
    if (!p->factory && local_call(6, p->ticket, 0) >> 31)
        return 0x800401fd; // CO_E_OBJNOTCONNECTED
    if (!equal_id(iid, &local_unknown) && !(p->factory && equal_id(iid, &local_factory)))
        return p->factory ? LOCAL_NO_IID : proxy_item_query(p, iid, out);
    proxy_add(o);
    *out = o;
    return 0;
}
static u32 proxy_wait(LocalProxy *p, void **out) {
    u32 hr, start = GetTickCount();
    for (;;) {
        u32 seen = news_number();
        hr = local_call(6, p->ticket, 0);
        if (hr != 0x8000000a || GetTickCount() - start >= 5000) break;
        if (!wxe_pump_activation()) news_answer(seen, start, 5000);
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
    if (!iid) return INVALID_ARG;
    // Only registered proxies can carry an interface that is not Automation.
    Guid class;
    void *remote;
    if (!equal_id(iid, &local_unknown) && !CoGetPSClsid(iid, &class) &&
        !remote_get(&((LocalProxy *)factory)->class, &local_factory, &remote)) {
        u32 made = ((Object *)remote)->vt->create(remote, NULL, iid, out);
        ((Object *)remote)->vt->release(remote);
        return made;
    }
    LocalProxy *p = malloc(sizeof *p);
    if (!p) return 0x8007000e;
    u32 ticket = __atomic_exchange_n(&((LocalProxy *)factory)->ticket, 0, __ATOMIC_ACQ_REL);
    // The first object uses the claim of the factory, each other a new one.
    if (!ticket) ticket = local_call(2, U(&((LocalProxy *)factory)->class), 0);
    if (!ticket || ticket >> 31) {
        free(p);
        return ticket ? ticket : CLASS_NOT_REG;
    }
    *p = (LocalProxy){{&vt}, ticket, 1, 0, NULL, {{0}}};
    u32 hr = local_call(8, ticket, 0);
    if (hr) {
        proxy_release(&p->base);
        return hr;
    }
    if (equal_id(iid, &local_unknown)) return proxy_wait(p, out);
    // The factory always creates IUnknown on its own STA. Query the requested
    // IID over that same ticket, retaining only the returned proxy reference.
    void *identity = NULL;
    hr = proxy_wait(p, &identity);
    if (hr >> 31) return hr; // proxy_wait released the failed activation.
    hr = proxy_query(identity, iid, out);
    proxy_release(identity);
    return hr;
}

static u32 API proxy_lock(Object *obj, int lock) {
    void *remote;
    if (remote_get(&((LocalProxy *)obj)->class, &local_factory, &remote)) return NOT_IMPL;
    u32 hr = ((u32 (API *)(void *, int))((void *const *)((Object *)remote)->vt)[4])(remote, lock);
    ((Object *)remote)->vt->release(remote);
    return hr;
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
    *p = (LocalProxy){{&vt.base}, ticket, 1, 1, NULL, *cls};
    *out = p;
    return 0;
}

static u32 local_count, rot_count, class_client_count;
static int rot_pump(u32 apt, u32 owner);
static int class_pump_clients(u32 apt, u32 owner);
static void class_leave(u32 apt);
static u32 class_accept(Registration *r);
// The registration reader pin protects both the instance and its binding.
static AutomationServer *class_bindings[MAX_CLASSES];
static u32 class_dispatch(Registration *r);
static void rot_unbind(AutomationServer *server);
static void local_clear(Registration *r) {
    enter();
    u32 ticket = r->ticket;
    Object *obj = r->instance;
    AutomationServer *binding = class_bindings[r - classes];
    class_bindings[r - classes] = NULL;
    r->ticket = 0;
    r->instance = NULL;
    __atomic_sub_fetch(&local_count, 1, __ATOMIC_RELAXED);
    leave();
    local_call(5, ticket, 0);
    rot_unbind(binding);
    if (obj) obj->vt->release(obj);
}

static u32 class_create(Registration *r, Object **instance) {
    Object *factory = NULL;
    u32 hr = outside_calls();
    if (hr) return hr;
    hr = r->object->vt->query(r->object, &local_factory, (void **)&factory);
    if (hr >> 31) return hr;
    if (!factory) return LOCAL_NO_IID;
    hr = factory->vt->create(factory, NULL, &local_unknown, (void **)instance);
    factory->vt->release(factory);
    if (hr >> 31) return hr;
    return *instance ? 0 : LOCAL_NO_IID;
}

// Called on the registering STA. Pin the slot across arbitrary callbacks,
// including a reentrant revoke or an apartment shutdown during CreateInstance.
static int sta_pump(void);
static int marshal_pump(void);
int wxe_pump_activation(void) {
    int handled = context_pump() | marshal_pump() | sta_pump() | remote_pump();
    if (!__atomic_load_n(&local_count, __ATOMIC_RELAXED) &&
        !__atomic_load_n(&class_client_count, __ATOMIC_RELAXED) &&
        !__atomic_load_n(&rot_count, __ATOMIC_RELAXED)) return handled;
    u32 apt, owner;
    if (caller(&apt, &owner) || !apt) return 0;
    if (__atomic_load_n(&class_client_count, __ATOMIC_RELAXED))
        handled |= class_pump_clients(apt, owner);
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r) {
        enter();
        if (!r->ticket || r->readers || r->owner != owner || r->apartment != apt) {
            leave();
            continue;
        }
        ++r->readers;
        leave();
        u32 action;
        if (r->local == 2) {
            action = class_accept(r);
        } else if ((action = local_call(3, r->ticket, 0)) == 1) {
            u32 hr = class_create(r, &r->instance);
            if (local_call(4, r->ticket, hr)) action = 2;
        } else if (!action && r->instance) {
            action = class_dispatch(r);
        }
        if (action == 1 || action == 2) handled = 1;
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
