// SPDX-License-Identifier: MIT
// Process-local, single-use stream transfers between pumping PE32 STAs.
// A client never calls the server vtable. Requests stay on the blocked
// caller's stack until the owner completes them or rejects a pending call.
#pragma once
typedef struct StaRequest {
    const WxeMethod *method;
    uintptr_t args[WXE_ABI_MAX_ARGS];
    u32 done, status;
} StaRequest;
typedef struct StaProxy {
    AutomationProxy iface;
    struct StaProxy *next;
    Object *value;
    StaRequest *pending;
    u32 apartment, owner, client, refs, busy;
} StaProxy;
static StaProxy *sta_list;
static u32 sta_count;

static u32 API sta_add(StaProxy *p) {
    enter();
    u32 n = ++p->refs;
    leave();
    return n;
}
static u32 API sta_release(StaProxy *p) {
    enter();
    u32 n = --p->refs;
    int destroy = !n && !p->value;
    leave();
    if (destroy) free(p);
    return n;
}
static u32 API sta_query(StaProxy *p, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || (!equal_id(iid, &local_unknown) && !equal_id(iid, &p->iface.iid)))
        return LOCAL_NO_IID;
    sta_add(p);
    *out = p;
    return 0;
}
static StaProxy *sta_alloc(const Guid *iid) {
    StaProxy *p = malloc(sizeof *p);
    if (!p) return NULL;
    *p = (StaProxy){0};
    p->refs = 1;
    AutomationProxy *a = &p->iface;
    a->vt = a->slots;
    a->iid = *iid;
    a->slots[0] = sta_query;
    a->slots[1] = sta_add;
    a->slots[2] = sta_release;
    if (equal_id(iid, &local_unknown)) return p;
    if (!wxe_abi_lookup_local(&a->shape, iid)) goto unsupported;
    a->slots[3] = automation_count;
    a->slots[4] = automation_info;
    a->slots[5] = automation_names;
    a->slots[6] = automation_dispatch;
    for (u32 slot = 7; slot < a->shape.slots; ++slot) {
        const WxeMethod *m = wxe_abi_method_local(&a->shape, slot);
        if (!m) goto unsupported;
        a->slots[slot] = automation_entries[slot][m->words];
    }
    return p;
unsupported:
    free(p);
    return NULL;
}
// Called with the table lock. Transfer exactly one owned reference.
static void sta_bind(StaProxy *p, Object *value, u32 apt, u32 owner, u32 client) {
    p->value = value;
    p->apartment = apt;
    p->owner = owner;
    p->client = client;
    p->next = sta_list;
    sta_list = p;
    __atomic_add_fetch(&sta_count, 1, __ATOMIC_RELEASE);
}
static u32 sta_unmarshal(const Guid *key, const Guid *iid, void **out) {
    u32 apt, owner;
    if (caller(&apt, &owner) || !apt || equal_id(iid, &local_unknown))
        return 0x800401fd;
    StaProxy *p = sta_alloc(iid);
    if (!p) return 0x800401fd;
    u32 current, principal_id;
    if (caller(&current, &principal_id) || current != apt || principal_id != owner) {
        free(p);
        return WRONG_THREAD;
    }
    enter();
    for (unsigned i = 0; i < 256; ++i) {
        struct MarshalEntry *e = &marshal_entries[i];
        if (!e->value || e->revoked || e->strong || e->readers || e->owner != owner ||
            !e->apartment || e->apartment == apt || !equal_id(&e->key, key) ||
            !equal_id(&e->iid, iid)) continue;
        sta_bind(p, e->value, e->apartment, owner, apt);
        e->value = NULL;
        *out = p;
        leave();
        return 0;
    }
    leave();
    free(p);
    return 0x800401fd;
}

static void sta_finish(StaRequest *r, u32 hr) {
    r->status = hr;
    __atomic_store_n(&r->done, 1, __ATOMIC_RELEASE);
}
// Remove a disconnected or unused binding under the lock, then drop the
// server reference on its original thread, outside the lock.
static int sta_collect(u32 apt, int disconnect) {
    enter();
    for (StaProxy **link = &sta_list; *link; link = &(*link)->next) {
        StaProxy *p = *link;
        if (p->apartment != apt || (!disconnect && p->refs)) continue;
        if (p->pending) {
            sta_finish(p->pending, 0x800401fd);
            p->pending = NULL;
        }
        if (p->busy) {
            p->apartment = 0;
            continue;
        }
        *link = p->next;
        __atomic_sub_fetch(&sta_count, 1, __ATOMIC_RELEASE);
        Object *obj = p->value;
        p->value = NULL;
        int destroy = !p->refs;
        leave();
        obj->vt->release(obj);
        if (destroy) free(p);
        return 1;
    }
    leave();
    return 0;
}
static void sta_disconnect(u32 apt) {
    if (apt) while (sta_collect(apt, 1)) {}
}
static int sta_pump(void) {
    if (!__atomic_load_n(&sta_count, __ATOMIC_ACQUIRE)) return 0;
    u32 apt, owner;
    if (caller(&apt, &owner) || !apt) return 0;
    if (sta_collect(apt, 0)) return 1;
    enter();
    for (StaProxy *p = sta_list; p; p = p->next) {
        if (p->apartment != apt || p->owner != owner || !p->pending) continue;
        StaRequest *r = p->pending;
        p->pending = NULL;
        ++p->busy;
        leave();
        u32 hr = automation_invoke(p->value, r->method, r->args);
        enter();
        int disconnected = !--p->busy && !p->apartment;
        if (disconnected) p->apartment = apt;
        sta_finish(r, hr);
        leave();
        if (disconnected) sta_disconnect(apt);
        return 1;
    }
    leave();
    return 0;
}
static u32 sta_send(StaProxy *p, StaRequest *r) {
    enter();
    if (!p->value || !p->apartment || p->pending) {
        leave();
        return 0x800401fd;
    }
    p->pending = r;
    leave();
    u32 start = GetTickCount();
    while (!__atomic_load_n(&r->done, __ATOMIC_ACQUIRE)) {
        wxe_pump_activation();
        if (GetTickCount() - start >= 30000) {
            enter();
            if (p->pending == r) {
                p->pending = NULL;
                leave();
                return 0x8001011f;
            }
            leave();
        }
        Sleep(1);
    }
    return r->status;
}
static u32 sta_call(AutomationProxy *self, u32 slot, const u32 *args) {
    StaProxy *p = (StaProxy *)self;
    u32 apt, owner;
    if (caller(&apt, &owner) || apt != p->client || owner != p->owner)
        return WRONG_THREAD;
    const WxeMethod *m = wxe_abi_method_local(&self->shape, slot);
    if (!m) return INVALID_ARG;
    StaRequest r = {.method = m};
    StaProxy *wrapped[WXE_ABI_MAX_ARGS] = {0};
    u32 hr = NOT_IMPL;
    sta_add(p);
    for (unsigned i = 0; i < m->count; ++i) {
        const WxeParam *param = m->args + i;
        // A null input needs no proxy. Never copy a typed pointer without an IID.
        if (param->vt == 29 && (param->flags != 1 || args[i])) goto done;
        r.args[i] = args[i];
        if (param->vt != 13 || !args[i]) continue;
        StaProxy *back = sta_alloc(&local_unknown);
        if (!back) { hr = 0x8007000e; goto done; }
        Object *obj = PTR(args[i]);
        obj->vt->add_ref(obj);
        u32 current, principal_id;
        if (caller(&current, &principal_id) || current != apt || principal_id != owner) {
            obj->vt->release(obj);
            free(back);
            hr = WRONG_THREAD;
            goto done;
        }
        enter();
        sta_bind(back, obj, apt, owner, p->apartment);
        leave();
        wrapped[i] = back;
        r.args[i] = U(back);
    }
    hr = sta_send(p, &r);
done:
    for (unsigned i = 0; i < m->count; ++i)
        if (wrapped[i]) sta_release(wrapped[i]);
    sta_release(p);
    return hr;
}
