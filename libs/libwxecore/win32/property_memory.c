// SPDX-License-Identifier: MIT
// PSCreateMemoryPropertyStore: an IPropertyStore that only lives in memory.
// Values can own objects of the program, so none of its code runs under the
// lock: a value is held while it is copied and released afterwards.
#include "property_keys.h"
#define API __stdcall
void *API CoTaskMemAlloc(size_t);
void API CoTaskMemFree(void *);
u32 API PropVariantClear(PropVariant *);
u32 API PropVariantCopy(PropVariant *, const PropVariant *);
DISPATCH_IMPORT void Sleep(u32);
enum { NO_INTERFACE = 0x80004002u, POINTER = 0x80004003u, OOM = 0x8007000eu, INVALID = 0x80070057u };

typedef struct { u32 refs; PropVariant value; } Held;
typedef struct { PropertyKey key; Held *held; } Entry;
typedef struct { const void *const *vt; u32 refs, count, room; int locked; Entry *entries; } Store;

static void lock(Store *s) { while (__atomic_exchange_n(&s->locked, 1, __ATOMIC_ACQUIRE)) Sleep(0); }
static void unlock(Store *s) { __atomic_store_n(&s->locked, 0, __ATOMIC_RELEASE); }
static void let_go(Held *h) {
    if (!h || __atomic_sub_fetch(&h->refs, 1, __ATOMIC_ACQ_REL)) return;
    PropVariantClear(&h->value);
    CoTaskMemFree(h);
}
static u32 find(const Store *s, const PropertyKey *key) {
    u32 i = 0;
    while (i < s->count && __builtin_memcmp(&s->entries[i].key, key, sizeof *key)) ++i;
    return i;
}

static u32 API query(Store *s, const u32 *iid, void **out) {
    static const u32 unknown[4] = {0, 0, 0xc0, 0x46000000}, own[4] = {0x886d8eeb, 0x44468cf2, 0xbacd028d, 0x99cfbd1d};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (__builtin_memcmp(iid, unknown, 16) && __builtin_memcmp(iid, own, 16)) return NO_INTERFACE;
    __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED);
    *out = s;
    return 0;
}
static u32 API add_ref(Store *s) { return __atomic_add_fetch(&s->refs, 1, __ATOMIC_RELAXED); }
static u32 API release(Store *s) {
    u32 left = __atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    for (u32 i = 0; i < s->count; ++i) let_go(s->entries[i].held);
    CoTaskMemFree(s->entries);
    CoTaskMemFree(s);
    return 0;
}
static u32 API get_count(Store *s, u32 *count) {
    if (!count) return POINTER;
    lock(s);
    *count = s->count;
    unlock(s);
    return 0;
}
static u32 API get_at(Store *s, u32 index, PropertyKey *key) {
    if (!key) return POINTER;
    lock(s);
    int found = index < s->count;
    if (found) *key = s->entries[index].key;
    unlock(s);
    return found ? 0 : INVALID;
}
// A property that is not there has the type VT_EMPTY.
static u32 API get_value(Store *s, const PropertyKey *key, PropVariant *out) {
    if (!key || !out) return POINTER;
    *out = (PropVariant){0};
    lock(s);
    u32 i = find(s, key);
    Held *held = i < s->count ? s->entries[i].held : NULL;
    if (held) __atomic_add_fetch(&held->refs, 1, __ATOMIC_RELAXED);
    unlock(s);
    if (!held) return 0;
    u32 hr = PropVariantCopy(out, &held->value);
    let_go(held);
    return hr;
}
static u32 API set_value(Store *s, const PropertyKey *key, const PropVariant *value) {
    if (!key || !value) return POINTER;
    Held *held = CoTaskMemAlloc(sizeof *held), *old = NULL;
    if (!held) return OOM;
    held->refs = 1;
    u32 hr = PropVariantCopy(&held->value, value);
    if (hr) return CoTaskMemFree(held), hr;
    lock(s);
    u32 i = find(s, key);
    if (i == s->count && s->count == s->room) {
        u32 room = s->room ? s->room * 2 : 8;
        Entry *more = room < 1u << 24 ? CoTaskMemAlloc(room * sizeof *more) : NULL;
        if (!more) {
            unlock(s);
            let_go(held);
            return OOM;
        }
        if (s->count) __builtin_memcpy(more, s->entries, s->count * sizeof *more);
        CoTaskMemFree(s->entries);
        s->entries = more, s->room = room;
    }
    if (i == s->count) ++s->count, s->entries[i].key = *key;
    else old = s->entries[i].held;
    s->entries[i].held = held;
    unlock(s);
    let_go(old);
    return 0;
}
static u32 API commit(Store *s) { return (void)s, 0; } // there is nothing behind the memory

u32 WIN(PSCreateMemoryPropertyStore, 8) PSCreateMemoryPropertyStore(const u32 *iid, void **out) {
    static const void *const table[] = {query, add_ref, release, get_count, get_at, get_value, set_value, commit};
    if (!out) return POINTER;
    *out = NULL;
    Store *s = CoTaskMemAlloc(sizeof *s);
    if (!s) return OOM;
    *s = (Store){.vt = table, .refs = 1};
    u32 hr = query(s, iid, out);
    release(s);
    return hr;
}
