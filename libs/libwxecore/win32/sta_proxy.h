// SPDX-License-Identifier: MIT
// Process-local, single-use stream transfers between pumping PE32 STAs.
// A client never calls the server vtable. Requests stay on the blocked
// caller's stack until the owner completes them or rejects a pending call.
#pragma once
#include "sta_shape.h"
static const Guid sta_dispatch_iid = {{[1]=4, [2]=2, [8]=0xc0, [15]=0x46}};
typedef struct { Variant *values; u32 *named; u32 count, named_count; } StaParams;
typedef struct {
    u32 code;
    u16 *source, *description, *help;
    u32 context;
    void *reserved;
    u32 (API *fill)(void *);
    u32 status;
} StaException;
// One interface or VARIANT of a call. The caller prepares it, the owner fills
// in what the method returned.
typedef struct {
    const StaNote *note;
    struct StaProxy *lent;   // stands for an interface of the caller
    struct StaProxy *proxy;  // prepared for a returned interface
    struct StaProxy *origin; // the returned interface belongs to the caller
    Object *object;          // as written by the method
    Guid iid;
    void *destination;
    Variant value;
    u32 bound;
} StaSlot;

typedef struct {
    const Guid *iid;
    u32 locale, count, member, *ids, *bad;
    u16 **names, flags;
    StaParams *params;
    Variant *output;
    StaException *exception;
    StaSlot result;
} StaDispatch;

typedef struct StaRequest {
    StaDispatch *dispatch;
    const StaMethod *raw;
    u32 raw_slot, *raw_args;
    StaSlot *slots;
    u32 slot_count;
    const WxeMethod *method;
    uintptr_t args[WXE_ABI_MAX_ARGS];
    struct StaProxy *result;
    u32 done, status, bound, caller;
} StaRequest;
typedef struct StaProxy {
    AutomationProxy iface;
    const StaShape *shape; // or NULL for a proxy with iface.shape
    struct StaProxy *next, *identity;
    Object *value;
    struct MarshalEntry *lease;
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
    StaProxy *identity = n ? NULL : p->identity;
    int destroy = !n && !p->value;
    leave();
    if (identity) sta_release(identity);
    if (destroy) free(p);
    return n;
}
static u32 API sta_query(StaProxy *, const Guid *, void **);
static u32 sta_send(StaProxy *, StaRequest *);
static int sta_scalar(u16 vt) {
    return (vt <= 14 || (vt >= 16 && vt <= 23)) &&
        vt != VT_DISPATCH && vt != VT_UNKNOWN && vt != VT_VARIANT;
}

static int sta_is_interface(u16 vt) { return vt == VT_DISPATCH || vt == VT_UNKNOWN; }
static int sta_hides_interface(const Variant *v);
static int sta_array_has_interface(const SafeArray *a) {
    if (!a || !a->data || a->width != sizeof(Variant)) return 0;
    u32 n = a->dims ? 1 : 0;
    for (u32 i = 0; i < a->dims; ++i) n *= a->bounds[i].count;
    for (const Variant *v = a->data; n; --n, ++v)
        if (sta_is_interface(v->type) || sta_hides_interface(v)) return 1;
    return 0;
}
// Interfaces inside arrays and references cannot be transferred.
static int sta_hides_interface(const Variant *v) {
    u16 element = v->type & 0xfff;
    if (!(v->type & 0xf000)) return 0;
    if (v->type == (VT_ARRAY | VT_VARIANT)) return sta_array_has_interface(v->object);
    if (v->type == (VT_BYREF | VT_VARIANT)) {
        const Variant *inner = v->object;
        return inner && (sta_is_interface(inner->type) || (inner->type & 0xf000));
    }
    return sta_is_interface(element) || element == VT_VARIANT;
}

static u32 API sta_query(StaProxy *, const Guid *, void **);
static StaProxy *sta_alloc(const Guid *iid);
static void sta_bind(StaProxy *p, Object *value, u32 apt, u32 owner, u32 client);
static StaProxy *sta_from(Object *obj) {
    return ((void *const *)obj->vt)[0] == (void *)sta_query ? (StaProxy *)obj : NULL;
}

// Gives the owner of p access to an interface of the calling apartment.
static u32 sta_lend(StaProxy *p, StaSlot *s, Object *obj, const Guid *iid, void **passed) {
    StaProxy *q = sta_from(obj);
    if (q && q->value && q->apartment == p->apartment && equal_id(&q->iface.iid, iid)) {
        *passed = q->value; // back to where it came from
        return 0;
    }
    StaProxy *back = sta_alloc(iid);
    if (!back) return NOT_IMPL;
    obj->vt->add_ref(obj);
    enter();
    sta_bind(back, obj, p->client, p->owner, p->apartment);
    leave();
    s->lent = back;
    *passed = back;
    return 0;
}
static u32 sta_lend_variant(StaProxy *p, StaSlot *s, Variant *v) {
    if (sta_hides_interface(v)) return NOT_IMPL;
    if (!sta_is_interface(v->type) || !v->object) return 0;
    return sta_lend(p, s, v->object, v->type == VT_DISPATCH ? &sta_dispatch_iid : &local_unknown, &v->object);
}

// Replaces what the owner must not use directly in the words of a call.
static u32 sta_prepare(StaProxy *p, const StaMethod *m, u32 *args, StaSlot *slots) {
    u32 hr = 0;
    for (u32 i = 0; i < m->count && !hr; ++i) {
        const StaNote *n = &m->notes[i];
        StaSlot *s = &slots[i];
        u32 *word = args + n->word;
        void *passed;
        s->note = n;
        if (n->kind == STA_IN_VARIANT) {
            Variant v;
            __builtin_memcpy(&v, word, sizeof v);
            hr = sta_lend_variant(p, s, &v);
            __builtin_memcpy(word, &v, sizeof v);
            continue;
        }
        if (!*word) continue;
        switch (n->kind) {
        case STA_VARIANT_ARRAY:
            passed = n->other & STA_ARRAY_POINTER ? *(void **)PTR(*word) : PTR(*word);
            if (n->other & STA_ARRAY_IN && sta_array_has_interface(passed)) return NOT_IMPL;
            if (n->other & STA_ARRAY_OUT && n->other & STA_ARRAY_POINTER) s->destination = PTR(*word);
            break;
        case STA_IN_INTERFACE:
            __builtin_memcpy(&s->iid, n->iid, sizeof s->iid);
            hr = sta_lend(p, s, PTR(*word), &s->iid, &passed);
            if (!hr) *word = U(passed);
            break;
        case STA_OUT_REQUESTED:
            if (!args[n->other]) return BAD_PTR;
            // fall through
        case STA_OUT_INTERFACE:
            __builtin_memcpy(&s->iid, n->kind == STA_OUT_REQUESTED ? PTR(args[n->other]) : n->iid, sizeof s->iid);
            s->destination = PTR(*word);
            *(void **)s->destination = NULL;
            s->proxy = sta_alloc(&s->iid);
            if (!s->proxy) hr = n->kind == STA_OUT_REQUESTED ? LOCAL_NO_IID : NOT_IMPL;
            *word = U(&s->object);
            break;
        case STA_IN_VARIANT_POINTER:
            s->value = *(const Variant *)PTR(*word);
            hr = sta_lend_variant(p, s, &s->value);
            *word = U(&s->value);
            break;
        case STA_CHANGED_VARIANT:
            s->value = *(const Variant *)PTR(*word);
            if (sta_is_interface(s->value.type) || sta_hides_interface(&s->value)) return NOT_IMPL;
            // fall through
        default:
            s->destination = PTR(*word);
            *word = U(&s->value);
        }
    }
    return hr;
}

// On the owner's thread: takes the returned interfaces out of the slots.
static u32 sta_returned(StaProxy *p, StaSlot *slots, u32 count) {
    u32 hr = 0;
    for (u32 i = 0; i < count; ++i) {
        StaSlot *s = &slots[i];
        if (!s->destination) continue;
        if (s->note->kind == STA_VARIANT_ARRAY) {
            SafeArray **array = s->destination;
            if (sta_array_has_interface(*array)) {
                SafeArrayDestroy(*array);
                *array = NULL;
                hr = NOT_IMPL;
            }
            continue;
        }
        if (s->note->kind >= STA_OUT_VARIANT) {
            if (sta_hides_interface(&s->value)) {
                VariantClear(&s->value);
                hr = NOT_IMPL;
            }
            if (!sta_is_interface(s->value.type) || !s->value.object) continue;
            s->object = s->value.object;
            s->value.object = NULL;
            s->iid = s->value.type == VT_DISPATCH ? sta_dispatch_iid : local_unknown;
        }
        if (!s->object) continue;
        StaProxy *q = sta_from(s->object);
        if (q && q->apartment == p->client) {
            s->origin = q;
            s->object = NULL;
        } else if (!s->proxy && !(s->proxy = sta_alloc(&s->iid))) hr = 0x8007000e;
    }
    return hr;
}

// Back on the caller's thread.
static int sta_collect(u32 apt, int disconnect);
static void sta_finish_slots(StaSlot *slots, u32 count, u32 hr) {
    for (u32 i = 0; i < count; ++i) {
        StaSlot *s = &slots[i];
        Object *result = NULL;
        if (s->lent) {
            // The object may live only until the caller goes on, for example
            // on its stack. Drop the reference now, not with the next message.
            u32 apt = s->lent->apartment;
            sta_release(s->lent);
            while (sta_collect(apt, 0)) {}
        }
        if (s->origin) {
            Object *own = s->origin->value;
            if (own) own->vt->query(own, &s->iid, (void **)&result);
            sta_release(s->origin);
        } else if (s->bound) result = (Object *)s->proxy;
        if (s->proxy && !s->bound) free(s->proxy);
        int ok = s->destination && !(hr >> 31);
        if (!ok && result) {
            result->vt->release(result);
            result = NULL;
        }
        if (!s->destination || s->note->kind == STA_VARIANT_ARRAY) continue;
        if (s->note->kind < STA_OUT_VARIANT) {
            if (ok) *(void **)s->destination = result;
            continue;
        }
        if (result) s->value.object = result;
        // The method may have released the old value even if it failed.
        if (ok || s->note->kind == STA_CHANGED_VARIANT) *(Variant *)s->destination = s->value;
    }
}

// Local STAs share memory. Borrow the caller's buffers only for the
// synchronous call. Never return owner interfaces or deferred callbacks.
static u32 sta_dispatch_owner(Object *obj, StaDispatch *call) {
    void *const *vt = (void *const *)obj->vt;
    if (call->names) {
        typedef u32 (API *Names)(Object *, const Guid *, u16 **, u32, u32, u32 *);
        if (!vt[5]) return NOT_IMPL;
        return ((Names)vt[5])(obj, call->iid, call->names, call->count, call->locale, call->ids);
    }
    typedef u32 (API *Invoke)(Object *, u32, const Guid *, u32, u16,
                              StaParams *, Variant *, StaException *, u32 *);
    if (!vt[6]) return NOT_IMPL;
    Variant value = {0};
    StaException ex = {0};
    u32 hr = ((Invoke)vt[6])(obj, call->member, call->iid, call->locale, call->flags,
        call->params, call->output ? &value : NULL, call->exception ? &ex : NULL, call->bad);
    if (hr == 0x80020009 && ex.fill) ex.fill(&ex);
    ex.fill = NULL;
    ex.reserved = NULL;
    if (call->exception) *call->exception = ex;
    if (hr >> 31) VariantClear(&value);
    else call->result.value = value;
    return hr;
}
static u32 sta_dispatch_send(StaProxy *p, StaDispatch *call) {
    u32 apt, owner;
    if (caller(&apt, &owner) || apt != p->client || owner != p->owner)
        return WRONG_THREAD;
    static const StaNote output = {.kind = STA_OUT_VARIANT};
    call->result = (StaSlot){.note = &output, .destination = call->output};
    StaRequest r = {.dispatch = call, .slots = &call->result, .slot_count = 1};
    sta_add(p);
    u32 hr = sta_send(p, &r);
    sta_finish_slots(&call->result, 1, hr);
    sta_release(p);
    return hr;
}
static u32 API sta_names(StaProxy *p, const Guid *iid, u16 **names, u32 count,
                         u32 locale, u32 *ids) {
    if (!iid || !names || !ids) return BAD_PTR;
    if (!count) return INVALID_ARG;
    StaDispatch call = {.iid=iid, .locale=locale, .names=names, .count=count, .ids=ids};
    return sta_dispatch_send(p, &call);
}
// Keep BYREF addresses in the client apartment. The owner sees only
// temporary cells, with one owned BSTR per distinct caller slot. Only
// successful Invoke calls commit their edits, including replacement BSTRs.
static u32 sta_dispatch_refs(StaProxy *p, StaDispatch *call, const StaParams *params) {
    // A synchronous wait can pump nested calls. Keep the cleanup bound
    // independent of both source and owner DISPPARAMS after dispatch.
    const u32 count = params->count;
    if (count > WXE_ABI_MAX_ARGS) return 0x8002000e; // DISP_E_BADPARAMCOUNT
    Variant values[WXE_ABI_MAX_ARGS] = {0}, cells[WXE_ABI_MAX_ARGS] = {0};
    void *targets[WXE_ABI_MAX_ARGS] = {0};
    u32 named[WXE_ABI_MAX_ARGS];
    StaParams local = {values, params->named_count ? named : NULL, count, params->named_count};
    for (u32 i = 0; i < params->named_count; ++i) named[i] = params->named[i];
    u32 hr = 0;
    for (u32 i = 0; i < count; ++i) {
        const Variant *arg = params->values + i;
        if (!(arg->type & VT_BYREF)) {
            hr = VariantCopy(&values[i], arg);
            if (hr) goto done;
            continue;
        }
        u16 vt = arg->type & ~VT_BYREF;
        u32 slot = 0;
        while (slot < i && targets[slot] != arg->object) ++slot;
        if (slot < i) {
            if (cells[slot].type != vt) { hr = INVALID_ARG; goto done; }
        } else {
            targets[i] = arg->object;
            Variant source = {.type = vt};
            __builtin_memcpy(&source.bits, targets[i], sizeof(u32));
            hr = VariantCopy(&cells[i], &source);
            if (hr) goto done;
        }
        values[i] = (Variant){.type = arg->type, .object = &cells[slot].bits};
    }
    call->params = &local;
    hr = sta_dispatch_send(p, call);
    if (!(hr >> 31)) {
        for (u32 i = 0; i < count; ++i) {
            if (!targets[i]) continue;
            if (cells[i].type == VT_BSTR) {
                u16 *old;
                __builtin_memcpy(&old, targets[i], sizeof old);
                SysFreeString(old);
            }
            __builtin_memcpy(targets[i], &cells[i].bits, sizeof(u32));
            cells[i].type = VT_EMPTY; // transfer ownership to the client
        }
    }
done:
    for (u32 i = 0; i < count; ++i) {
        VariantClear(&cells[i]);
        VariantClear(&values[i]);
    }
    return hr;
}

static u32 API sta_invoke(StaProxy *p, u32 member, const Guid *iid, u32 locale,
                          u16 flags, StaParams *params, Variant *output, StaException *ex, u32 *bad) {
    if (!iid || !params) return BAD_PTR;
    if (params->named_count > params->count || (params->count && !params->values)
        || (params->named_count && !params->named)) return INVALID_ARG;
    int byref = 0, interfaces = 0;
    for (u32 i = 0; i < params->count; ++i) {
        const Variant *arg = params->values + i;
        if (sta_scalar(arg->type)) continue;
        if (sta_is_interface(arg->type)) {
            interfaces = 1;
            continue;
        }
        if (arg->type != (VT_BYREF | VT_I4) && arg->type != (VT_BYREF | VT_BSTR))
            return NOT_IMPL;
        if (!arg->object) return BAD_PTR;
        byref = 1;
    }
    StaDispatch call = {.iid=iid, .locale=locale, .member=member, .flags=flags,
        .params=params, .output=output, .exception=ex, .bad=bad};
    if (interfaces) {
        if (byref) return NOT_IMPL;
        if (params->count > WXE_ABI_MAX_ARGS) return 0x8002000e; // DISP_E_BADPARAMCOUNT
        u32 apt, owner, hr = 0;
        if (caller(&apt, &owner) || apt != p->client || owner != p->owner) return WRONG_THREAD;
        Variant values[WXE_ABI_MAX_ARGS];
        StaSlot lent[WXE_ABI_MAX_ARGS] = {0};
        StaParams local = {values, params->named, params->count, params->named_count};
        sta_add(p);
        for (u32 i = 0; i < params->count && !hr; ++i) {
            values[i] = params->values[i];
            hr = sta_lend_variant(p, &lent[i], &values[i]);
        }
        call.params = &local;
        if (!hr) hr = sta_dispatch_send(p, &call);
        sta_finish_slots(lent, params->count, hr);
        sta_release(p);
        return hr;
    }
    return byref ? sta_dispatch_refs(p, &call, params) : sta_dispatch_send(p, &call);
}
// Tables for interfaces after IUnknown and after IDispatch.
static void **sta_table(int dispatch) {
    static void *tables[2][STA_SLOTS];
    void **t = tables[dispatch];
    if (__atomic_load_n(&t[0], __ATOMIC_ACQUIRE)) return t;
    for (u32 i = 1; i < STA_SLOTS; ++i) t[i] = wxe_sta_entries[i];
    t[1] = sta_add;
    t[2] = sta_release;
    if (dispatch) {
        t[3] = automation_count;
        t[4] = automation_info;
        t[5] = sta_names;
        t[6] = sta_invoke;
    }
    __atomic_store_n(&t[0], (void *)sta_query, __ATOMIC_RELEASE);
    return t;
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
    int dispatch = equal_id(iid, &sta_dispatch_iid);
    p->shape = dispatch ? NULL : wxe_sta_shape(iid);
    if (p->shape) {
        a->vt = sta_table(p->shape->first == 7);
        return p;
    }
    // Libraries in the older format describe fewer signatures.
    if (!dispatch && !wxe_abi_lookup_local(&a->shape, iid)) goto unsupported;
    u32 first = dispatch ? 7 : wxe_abi_first_slot(&a->shape);
    if (first == 7) {
        a->slots[3] = automation_count;
        a->slots[4] = automation_info;
        a->slots[5] = sta_names;
        a->slots[6] = sta_invoke;
    }
    if (dispatch) return p;
    for (u32 slot = first; slot < a->shape.slots; ++slot) {
        const WxeMethod *m = wxe_abi_method_local(&a->shape, slot);
        if (!m) goto unsupported;
        a->slots[slot] = automation_entries[slot][m->words];
    }
    return p;
unsupported:
    free(p);
    return NULL;
}
// Called with the table lock. Transfer one owned reference or a strong table lease.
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
    for (unsigned i = 0; i < MARSHAL_ENTRIES; ++i) {
        struct MarshalEntry *e = &marshal_entries[i];
        if (!e->value || e->revoked || (!e->strong && e->readers) ||
            e->readers == UINT32_MAX || e->owner != owner ||
            !e->apartment || e->apartment == apt || !equal_id(&e->key, key) ||
            !equal_id(&e->iid, iid)) continue;
        // Preserve IUnknown identity for repeated reads on one client STA.
        if (e->strong) {
            for (StaProxy *q = sta_list; q; q = q->next) {
                if (q->lease != e || q->client != apt || !q->refs ||
                    q->apartment != e->apartment) continue;
                ++q->refs;
                *out = q;
                leave();
                free(p);
                return 0;
            }
        }
        sta_bind(p, e->value, e->apartment, owner, apt);
        // TABLESTRONG streams are reusable. Pin the table reference for
        // this proxy without calling the object on the receiving STA.
        if (e->strong) {
            ++e->readers;
            p->lease = e;
        } else {
            e->value = NULL;
        }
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
    u32 caller = r->caller; // the request is gone once it is done
    __atomic_store_n(&r->done, 1, __ATOMIC_RELEASE);
    news_tell(caller);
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
        struct MarshalEntry *lease = p->lease;
        p->value = NULL;
        int destroy = !p->refs;
        leave();
        if (lease) marshal_drop(lease);
        else obj->vt->release(obj);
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
        // The server writes its own interface pointer into an owner-local
        // variable. The waiting caller only ever receives the prepared proxy.
        Object *result = NULL;
        u32 hr;
        if (r->dispatch) {
            hr = sta_dispatch_owner(p->value, r->dispatch);
        } else if (r->raw) {
            r->raw_args[0] = U(p->value);
            hr = wxe_sta_raw_call(((void *const *)p->value->vt)[r->raw_slot], r->raw_args, r->raw->words + 1);
        } else if (r->method) {
            if (r->result) r->args[r->method->count - 1] = U(&result);
            hr = automation_invoke(p->value, r->method, r->args);
            if (r->result && r->method->args[r->method->count - 1].vt == 24 &&
                !(hr >> 31) && !result) hr = LOCAL_NO_IID;
        } else {
            hr = p->value->vt->query(p->value, &r->result->iface.iid, (void **)&result);
            if (!(hr >> 31) && !result) hr = LOCAL_NO_IID;
        }
        if (r->slot_count && !(hr >> 31)) {
            u32 status = sta_returned(p, r->slots, r->slot_count);
            if (status) hr = status;
        }
        enter();
        for (u32 i = 0; i < r->slot_count && !(hr >> 31) && p->apartment; ++i) {
            StaSlot *s = &r->slots[i];
            if (!s->object) continue;
            sta_bind(s->proxy, s->object, apt, owner, p->client);
            s->object = NULL;
            s->bound = 1;
        }
        if (result && !(hr >> 31) && p->apartment) {
            if (!r->method) {
                StaProxy *identity = p->identity ? p->identity : p;
                ++identity->refs;
                r->result->identity = identity;
            }
            sta_bind(r->result, result, apt, owner, p->client);
            r->bound = 1;
            result = NULL;
        }
        if (!p->apartment) hr = 0x800401fd;
        int disconnected = !--p->busy && !p->apartment;
        if (disconnected) p->apartment = apt;
        Object *unused[STA_NOTES];
        u32 unused_count = 0;
        for (u32 i = 0; i < r->slot_count; ++i)
            if (r->slots[i].object) unused[unused_count++] = r->slots[i].object;
        sta_finish(r, hr); // the request is gone from here on
        leave();
        while (unused_count) {
            Object *o = unused[--unused_count];
            o->vt->release(o);
        }
        if (result) result->vt->release(result);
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
    r->caller = GetCurrentThreadId();
    p->pending = r;
    u32 owner = p->apartment;
    leave();
    news_tell(owner);
    u32 start = GetTickCount();
    for (;;) {
        u32 seen = news_number();
        if (__atomic_load_n(&r->done, __ATOMIC_ACQUIRE)) break;
        int served = wxe_pump_activation();
        if (GetTickCount() - start >= 30000) {
            enter();
            if (p->pending == r) {
                p->pending = NULL;
                leave();
                return 0x8001011f;
            }
            leave();
        }
        if (!served) news_wait(seen, 0, NULL, NEWS_ANSWER);
    }
    return r->status;
}
static u32 API sta_query(StaProxy *p, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return LOCAL_NO_IID;
    u32 apt, owner;
    if (caller(&apt, &owner) || apt != p->client || owner != p->owner)
        return WRONG_THREAD;
    StaProxy *identity = p->identity ? p->identity : p;
    if (equal_id(iid, &local_unknown) || equal_id(iid, &identity->iface.iid)) p = identity;
    else if (!equal_id(iid, &p->iface.iid)) {
        sta_add(p);
        StaRequest r = {.result = sta_alloc(iid)};
        u32 hr = r.result ? sta_send(p, &r) : LOCAL_NO_IID;
        if (r.bound) *out = r.result;
        else free(r.result);
        sta_release(p);
        return hr;
    }
    sta_add(p);
    *out = p;
    return 0;
}

static u32 sta_call(AutomationProxy *self, u32 slot, const u32 *args) {
    StaProxy *p = (StaProxy *)self;
    u32 apt, owner;
    if (caller(&apt, &owner) || apt != p->client || owner != p->owner)
        return WRONG_THREAD;
    const WxeMethod *m = wxe_abi_method_local(&self->shape, slot);
    if (!m) return INVALID_ARG;
    StaRequest r = {.method = m};
    void **destination = NULL;
    Guid service_ids[2];
    Variant optional[WXE_ABI_MAX_ARGS] = {0};
    StaProxy *wrapped[WXE_ABI_MAX_ARGS] = {0};
    u32 hr = NOT_IMPL;
    sta_add(p);
    for (unsigned i = 0; i < m->count; ++i) {
        const WxeParam *param = m->args + i;
        if (param->vt == VT_VARIANT) {
            const Variant *v = PTR(args[i]);
            if (v) {
                if (!sta_scalar(v->type)) goto done;
                u32 status = VariantCopy(&optional[i], v);
                if (status) { hr = status; goto done; }
            } else {
                optional[i] = (Variant){.type=10, .number=(int32_t)0x80020004};
            }
            r.args[i] = U(&optional[i]);
            continue;
        }
        if (param->vt == 72) {
            if (i >= 2 || !args[i]) { hr = BAD_PTR; goto done; }
            service_ids[i] = *(const Guid *)PTR(args[i]);
            r.args[i] = U(&service_ids[i]);
            continue;
        }
        if (param->vt == 24) {
            // QueryService writes an owner-side interface. Prepare the proxy
            // for the requested IID before the call, as for typed results.
            if (!args[i]) { hr = BAD_PTR; goto done; }
            destination = PTR(args[i]);
            *destination = NULL;
            r.result = sta_alloc(&service_ids[1]);
            if (!r.result) { hr = LOCAL_NO_IID; goto done; }
            continue;
        }
        if (param->vt == 29 && param->flags == 10) {
            if (!args[i]) { hr = BAD_PTR; goto done; }
            destination = PTR(args[i]);
            *destination = NULL;
            const unsigned char *bytes = wxe_abi_result_iid(&self->shape, slot);
            if (!bytes) goto done;
            Guid iid;
            for (unsigned j = 0; j < 16; ++j) iid.bytes[j] = bytes[j];
            r.result = sta_alloc(&iid);
            if (!r.result) goto done;
            continue;
        }
        if (param->vt == 29 && args[i]) goto done;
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
    if (r.bound) *destination = r.result;
    else if (r.result) free(r.result);
    for (unsigned i = 0; i < m->count; ++i) {
        if (wrapped[i]) sta_release(wrapped[i]);
        if (optional[i].type) VariantClear(&optional[i]);
    }
    sta_release(p);
    return hr;
}

static u32 sta_raw_method(StaProxy *p, u32 slot, const u32 *words) {
    const StaMethod *m = &p->shape->methods[slot - p->shape->first];
    u32 apt, owner;
    if (caller(&apt, &owner) || apt != p->client || owner != p->owner) return WRONG_THREAD;
    if (!m->callable) return NOT_IMPL;
    u32 args[STA_WORDS + 1];
    __builtin_memcpy(args + 1, words, m->words * sizeof(u32));
    StaSlot slots[STA_NOTES] = {0};
    sta_add(p);
    u32 hr = sta_prepare(p, m, args + 1, slots);
    if (!hr) {
        StaRequest r = {.raw = m, .raw_slot = slot, .raw_args = args, .slots = slots, .slot_count = m->count};
        hr = sta_send(p, &r);
    }
    sta_finish_slots(slots, m->count, hr);
    sta_release(p);
    return hr;
}

// IEnumVARIANT::Next, one element at a time.
static u32 sta_next_variants(StaProxy *p, u32 count, Variant *out, u32 *fetched) {
    if (fetched) *fetched = 0;
    if (!out || (count != 1 && !fetched)) return INVALID_ARG;
    u32 hr = 0, done = 0;
    for (; done < count; ++done) {
        u32 got = 0, args[3] = {1, U(&out[done]), U(&got)};
        hr = sta_raw_method(p, STA_ENUM_NEXT, args);
        if (hr || !got) break;
    }
    if (hr >> 31) {
        while (done) VariantClear(&out[--done]);
        return hr;
    }
    if (fetched) *fetched = done;
    return done < count;
}

// Calls through sta_table arrive here with the caller's stack.
u32 __cdecl wxe_sta_enter(u32 slot, u32 *frame, u32 *words) {
    StaProxy *p = PTR(frame[0]);
    if (slot >= p->shape->slots) return NOT_IMPL; // not a method of the interface
    *words = p->shape->methods[slot - p->shape->first].words;
    if (p->shape == &wxe_sta_enum_variant && slot == STA_ENUM_NEXT)
        return sta_next_variants(p, frame[1], PTR(frame[2]), PTR(frame[3]));
    return sta_raw_method(p, slot, frame + 1);
}
