// SPDX-License-Identifier: MIT
// Both endpoints resolve the parameter type from their own parent library.
// A callback lease is pumped by its original STA, like a class instance.
int wxe_callback_read(const void *, int, unsigned, unsigned, void *, unsigned);
static int callback_type(const Guid *parent, int embedded, u32 slot, u32 index,
                         Guid *iid, WxeInterface *shape) {
    u8 data[16 + WXE_ABI_MAX_BYTES];
    int n = wxe_callback_read(parent, embedded, slot, index, data, sizeof data);
    if (n <= 16 || (unsigned)n > sizeof data) return 0;
    __builtin_memcpy(iid, data, 16);
    return wxe_abi_decode(shape, iid, data + 16, n - 16);
}

static u32 offer_callback(AutomationProxy *target, u32 slot, u32 index, Object *obj, u32 *out) {
    u32 apt, owner, hr = caller(&apt, &owner);
    if (hr || !apt) return hr ? hr : NOT_IMPL;
    AutomationServer *binding = malloc(sizeof *binding);
    if (!binding) return 0x8007000e;
    if (!callback_type(&target->iid, 0, slot, index, &binding->iid, &binding->shape)) {
        free(binding);
        return LOCAL_NO_IID;
    }
    Object *typed = NULL;
    hr = obj->vt->query(obj, &binding->iid, (void **)&typed);
    if (hr >> 31 || !typed) {
        free(binding);
        return hr >> 31 ? hr : LOCAL_NO_IID;
    }
    binding->obj = typed;
    obj->vt->add_ref(obj);
    // QueryInterface and AddRef may run arbitrary code, including teardown.
    u32 current, principal_id;
    if (caller(&current, &principal_id) || current != apt || principal_id != owner) {
        rot_unbind(binding);
        obj->vt->release(obj);
        return 0x80010108;
    }
    u32 ticket = local_call(20, target->root->ticket, 0);
    if (ticket && !(ticket >> 31)) {
        enter();
        for (RotLease *l = class_clients; l < class_clients + MAX_CLASSES; ++l) {
            if (l->ticket) continue;
            *l = (RotLease){ticket, apt, owner, obj, binding};
            __atomic_add_fetch(&class_client_count, 1, __ATOMIC_RELAXED);
            leave();
            *out = ticket;
            return 0;
        }
        leave();
        local_call(22, ticket, 0);
        ticket = 0x8007000e;
    }
    rot_unbind(binding);
    obj->vt->release(obj);
    return ticket ? ticket : LOCAL_NO_IID;
}

static void finish_callback(u32 ticket) {
    // A retained proxy remains callable after the parent call has returned.
    if (local_call(22, ticket, 0) == 1) return;
    enter();
    for (RotLease *l = class_clients; l < class_clients + MAX_CLASSES; ++l) {
        if (l->ticket != ticket) continue;
        RotLease held = *l;
        *l = (RotLease){0};
        __atomic_sub_fetch(&class_client_count, 1, __ATOMIC_RELAXED);
        leave();
        rot_unbind(held.automation);
        held.obj->vt->release(held.obj);
        return;
    }
    leave();
}

static u32 accept_callback(u32 parent, const Guid *type, const WxeMethod *method,
                           CallbackRef ref, AutomationProxy **out) {
    static const Vtable vt = {proxy_query, proxy_add, proxy_release, NULL};
    if (!ref.ticket || ref.index >= method->count || method->args[ref.index].vt != 29)
        return INVALID_ARG;
    WxeInterface expected;
    Guid iid;
    if (!callback_type(type, 1, method->slot, ref.index, &iid, &expected))
        return LOCAL_NO_IID;
    LocalProxy *p = malloc(sizeof *p);
    if (!p) return 0x8007000e;
    u32 hr = local_call(21, ref.ticket, parent);
    if (hr) { free(p); return hr; }
    *p = (LocalProxy){{&vt}, ref.ticket, 1, 0, NULL, {{0}}};
    hr = proxy_bound_query(p, &iid, (void **)out, &expected);
    proxy_release(&p->base);
    return hr;
}
