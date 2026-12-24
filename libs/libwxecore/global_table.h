// SPDX-License-Identifier: MIT
// The global interface table of a process. An entry keeps its object until it
// is revoked. Another apartment gets the object itself if that is safe: when
// it lives in the MTA, or when it declares that any thread may call it.
#pragma once
typedef struct GlobalEntry GlobalEntry;
struct GlobalEntry { GlobalEntry *next; Object *value; u32 cookie, apartment, agile; };
static GlobalEntry *global_entries;
static u32 global_sequence;
static const Guid gt_class = {{0x23, 3, [8] = 0xc0, [15] = 0x46}};
static const Guid gt_iid = {{0x46, 1, [8] = 0xc0, [15] = 0x46}};
static const Guid gt_factory_iid = {{1, [8] = 0xc0, [15] = 0x46}};
static const Guid gt_agile_iid = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
static uint32_t caller(uint32_t *, uint32_t *);

// IAgileObject, or an IMarshal that hands out the object within the process
static int gt_agile(Object *object) {
    void *view = NULL;
    if (!object->vt->query(object, &gt_agile_iid, &view) && view) {
        ((Object *)view)->vt->release(view);
        return 1;
    }
    view = NULL;
    if (object->vt->query(object, &fm_marshal, &view) || !view) return 0;
    typedef u32 (*ClassOf)(void *, const Guid *, void *, u32, void *, u32, Guid *);
    Guid id = {{0}};
    u32 hr = (*(const ClassOf *const *)view)[3](view, &fm_unknown, object, 3, NULL, 0, &id);
    ((Object *)view)->vt->release(view);
    return !hr && equal_id(&id, &fm_class);
}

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
    *entry = (GlobalEntry){NULL, value, 0, apartment, !apartment || gt_agile(value)};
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
    hr = INVALID_ARG;
    enter();
    for (GlobalEntry *e = global_entries; e; e = e->next) {
        if (e->cookie != cookie) continue;
        if (!e->agile && e->apartment != apartment) {
            hr = WRONG_THREAD;
            break;
        }
        value = e->value;
        value->vt->add_ref(value); // counts only, never calls back
        break;
    }
    leave();
    if (!value) {
        // Its calls would have to run on the thread of the other apartment.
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
