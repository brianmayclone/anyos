// SPDX-License-Identifier: MIT
// No COM marshaler is available. Keep strong registrations visible only
// to their originating apartment and principal. Use immutable WXE monikers
// for comparisons so no application call ever runs under the table lock.
#ifdef _M_IX86
void API GetSystemTimeAsFileTime(int64_t *);
#else
__declspec(dllimport) void GetSystemTimeAsFileTime(int64_t *);
#endif
typedef struct {
    const void *const *vt;
    uint32_t refs;
} RunningTable;
typedef struct {
    Registration reg;
    LocalMoniker *name;
    int64_t changed;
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
static uint32_t API rot_register(RunningTable *t, uint32_t flags, Object *obj,
                                 LocalMoniker *name, uint32_t *cookie) {
    (void)t;
    if (!cookie) return BAD_PTR;
    *cookie = 0;
    if (!obj || !name || (flags & ~3u)) return INVALID_ARG;
    if (flags & 2) return DENIED;
    // Weak references require a marshaler to observe the last strong release.
    if (!(flags & 1) || name->vt != mk_methods) return NOT_IMPL;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    int64_t now;
    GetSystemTimeAsFileTime(&now);
    obj->vt->add_ref(obj);
    mk_add(name);
    enter();
    int duplicate = rot_find(apt, owner, name, 0) != NULL;
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        RunningEntry *e = running + i;
        if (e->reg.object || running_sequence == UINT32_MAX) continue;
        *cookie = ++running_sequence;
        *e = (RunningEntry){.reg = {.object = obj, .owner = owner, .apartment = apt, .cookie = *cookie},
                            .name = name, .changed = now};
        break;
    }
    leave();
    if (*cookie) return duplicate ? 0x401e7 : 0;
    mk_release(name);
    obj->vt->release(obj);
    return 0x8007000eu;
}
// A GetObject reader may be in an application AddRef during revocation.
// The last reader takes ownership of the table's outstanding reference.
static void rot_detach(RunningEntry *e) {
    LocalMoniker *name = e->name;
    e->name = NULL;
    e->reg.cookie = 0;
    Object *obj = detach(&e->reg);
    leave();
    mk_release(name);
    if (obj) obj->vt->release(obj);
}
static void rot_leave(uint32_t apt) {
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        enter();
        if (running[i].reg.cookie && running[i].reg.apartment == apt)
            rot_detach(&running[i]);
        else leave();
    }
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
