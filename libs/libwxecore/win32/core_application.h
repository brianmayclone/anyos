// SPDX-License-Identifier: MIT
// CoreApplication.Properties is process-local, unlike LocalSettings. Retain
// the supplied IInspectable rather than serializing only scalar values.
#pragma once
typedef struct CoreEntry CoreEntry;
struct CoreEntry {
    CoreEntry *next;
    void *key, *value;
    u32 refs;
};
typedef u32 (*CoreRef)(void *);
static CoreEntry *core_entries;
static u32 core_count;
static u8 core_busy;
static void core_enter(void) {
    while (__atomic_test_and_set(&core_busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void core_leave(void) { __atomic_clear(&core_busy, __ATOMIC_RELEASE); }
static void core_drop(CoreEntry *e) {
    if (e && !__atomic_sub_fetch(&e->refs, 1, __ATOMIC_ACQ_REL)) {
        WindowsDeleteString(e->key);
        if (e->value) (*(CoreRef **)e->value)[2](e->value);
        free(e);
    }
}
u32 WindowsCompareStringOrdinal(void *, void *, int *);
static CoreEntry **core_find(void *key) {
    CoreEntry **at = &core_entries;
    while (*at) {
        int order;
        if (!WindowsCompareStringOrdinal((*at)->key, key, &order) && !order) break;
        at = &(*at)->next;
    }
    return at;
}
static u32 core_lookup(Object *o, void *key, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    core_enter();
    CoreEntry *e = *core_find(key);
    // Pin the entry before unlocking. No client callbacks under the lock.
    if (e) __atomic_add_fetch(&e->refs, 1, __ATOMIC_RELAXED);
    core_leave();
    if (!e) return BOUNDS;
    *out = e->value;
    if (e->value) (*(CoreRef **)e->value)[1](e->value);
    core_drop(e);
    return 0;
}
static u32 core_size(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    core_enter();
    *out = core_count;
    core_leave();
    return 0;
}
static u32 core_has(Object *o, void *key, u8 *out) {
    (void)o;
    if (!out) return POINTER;
    core_enter();
    *out = *core_find(key) != NULL;
    core_leave();
    return 0;
}
static u32 core_insert(Object *o, void *key, void *value, u8 *replaced) {
    (void)o;
    if (!replaced) return POINTER;
    *replaced = 0;
    CoreEntry *e = malloc(sizeof *e);
    if (!e) return NOMEM;
    u32 hr = WindowsDuplicateString(key, &e->key);
    if (hr) { free(e); return hr; }
    e->refs = 1;
    e->value = value;
    if (value) (*(CoreRef **)value)[1](value);
    core_enter();
    CoreEntry **at = core_find(key), *old = *at;
    if (!old) ++core_count;
    e->next = old ? old->next : NULL;
    *at = e;
    core_leave();
    *replaced = old != NULL;
    core_drop(old);
    return 0;
}
static u32 core_remove(Object *o, void *key) {
    (void)o;
    core_enter();
    CoreEntry **at = core_find(key), *old = *at;
    if (old) { *at = old->next; --core_count; }
    core_leave();
    if (!old) return BOUNDS;
    core_drop(old);
    return 0;
}
static u32 core_clear(Object *o) {
    (void)o;
    core_enter();
    CoreEntry *all = core_entries;
    core_entries = NULL;
    core_count = 0;
    core_leave();
    while (all) {
        CoreEntry *next = all->next;
        core_drop(all);
        all = next;
    }
    return 0;
}
static u32 core_id(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 name[256];
    u32 n = 256;
    int err = GetCurrentApplicationUserModelId(&n, name);
    if (err) return 0x80070000u | (u32)err;
    for (u32 i = 0; i + 1 < n; ++i)
        if (name[i] == '!') return WindowsCreateString(name + i + 1, n - i - 2, out);
    return BAD_ARG;
}
static u32 core_properties(Object *o, void **out) {
    (void)o;
    return make(CORE_PROPERTIES, NULL, NULL, out);
}
static u32 core_unsupported(Object *o, ...) { (void)o; return NOT_IMPL; }
