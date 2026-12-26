// SPDX-License-Identifier: MIT
// The global interface table of a process. An entry keeps its object until it
// is revoked. Another apartment gets a proxy, or the object itself if that is
// safe: when it lives in the MTA, or when any thread may call it.
#pragma once
#include "win32/rpc.h"
typedef struct GlobalEntry GlobalEntry;
struct GlobalEntry {
    GlobalEntry *next;
    Object *value;
    u32 cookie, apartment, agile;
    int shared; // `packed` makes proxies in other apartments
    uint8_t packed[WXE_COM_REFERENCE];
};
u32 wxe_com_pack_table(Object *, const Guid *, uint8_t *);
u32 wxe_com_unpack(const uint8_t *, void **);
u32 wxe_com_forget(const uint8_t *);
static GlobalEntry *global_entries;
static u32 global_sequence;
static const Guid gt_class = {{0x23, 3, [8] = 0xc0, [15] = 0x46}};
static const Guid gt_iid = {{0x46, 1, [8] = 0xc0, [15] = 0x46}};
static const Guid gt_factory_iid = {{1, [8] = 0xc0, [15] = 0x46}};
static uint32_t caller(uint32_t *, uint32_t *);

static u32 gt_register(void *self, Object *object, const Guid *iid, u32 *cookie) {
    (void)self;
    if (!object || !iid || !cookie) return INVALID_ARG;
    *cookie = 0;
    u32 apartment, owner, hr = caller(&apartment, &owner);
    if (hr) return hr;
    void *value = NULL;
    hr = object->vt->query(object, iid, &value);
    if (hr || !value) return hr ? hr : 0x80004002u;
    GlobalEntry *entry = malloc(sizeof *entry);
    if (!entry) {
        ((Object *)value)->vt->release(value);
        return 0x8007000eu;
    }
    *entry = (GlobalEntry){.value = value, .apartment = apartment, .agile = !apartment || is_agile(value)};
    // Here, in its own apartment. Later the others need not wait for it. An
    // interface without a proxy stays with this apartment.
    entry->shared = !entry->agile && !wxe_com_pack_table(value, iid, entry->packed);
    enter();
    do {
        entry->cookie = ++global_sequence;
        for (GlobalEntry *e = global_entries; e; e = e->next)
            if (e->cookie == entry->cookie) entry->cookie = 0;
    } while (!entry->cookie);
    entry->next = global_entries;
    global_entries = entry;
    *cookie = entry->cookie;
    leave();
    return 0;
}
static u32 gt_revoke(void *self, u32 cookie) {
    (void)self;
    enter();
    GlobalEntry **at = &global_entries;
    while (*at && (*at)->cookie != cookie) at = &(*at)->next;
    GlobalEntry *entry = *at;
    if (entry) *at = entry->next;
    leave();
    if (!entry) return INVALID_ARG;
    if (entry->shared) wxe_com_forget(entry->packed);
    entry->value->vt->release(entry->value);
    free(entry);
    return 0;
}
static u32 gt_get(void *self, u32 cookie, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    u32 apartment, owner, hr = caller(&apartment, &owner);
    if (hr) return hr;
    Object *value = NULL;
    uint8_t packed[WXE_COM_REFERENCE];
    int shared = 0;
    hr = INVALID_ARG;
    enter();
    for (GlobalEntry *e = global_entries; e; e = e->next) {
        if (e->cookie != cookie) continue;
        if (!e->agile && e->apartment != apartment) {
            hr = WRONG_THREAD;
            shared = e->shared;
            if (shared) __builtin_memcpy(packed, e->packed, sizeof packed);
            break;
        }
        value = e->value;
        value->vt->add_ref(value); // counts only, never calls back
        break;
    }
    leave();
    if (shared) {
        void *proxy = NULL;
        hr = wxe_com_unpack(packed, &proxy);
        if (hr) return hr;
        value = proxy;
    }
    if (!value) {
        if (hr == (u32)WRONG_THREAD) OutputDebugStringA("wxe com: global interface belongs to another apartment\n");
        return hr;
    }
    hr = value->vt->query(value, iid, out);
    value->vt->release(value);
    return hr;
}

static u32 gt_refs(void *self) { (void)self; return 1; }
static u32 gt_query(void *, const Guid *, void **);
static const void *const gt_methods[] = {gt_query, gt_refs, gt_refs, gt_register, gt_revoke, gt_get};
static const void *const *const gt_table = gt_methods;
static u32 gt_query(void *self, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &fm_unknown) && !equal_id(iid, &gt_iid)) return 0x80004002u;
    *out = self;
    return 0;
}
static u32 gt_factory_query(void *self, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &fm_unknown) && !equal_id(iid, &gt_factory_iid)) return 0x80004002u;
    *out = self;
    return 0;
}
static u32 gt_create(void *self, void *outer, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = NULL;
    return outer ? 0x80040110u : gt_query((void *)&gt_table, iid, out);
}
static u32 gt_lock(void *self, int lock) { (void)self; (void)lock; return 0; }
static const void *const gt_factory_methods[] = {gt_factory_query, gt_refs, gt_refs, gt_create, gt_lock};
static const void *const *const gt_factory = gt_factory_methods;
