// SPDX-License-Identifier: MIT
// IShellItemArray and its IEnumShellItems. The list never changes, so both
// need no lock except for the position of an enumeration.
#include "dispatcher.h"
#include "item_array.h"
#define API __stdcall
#ifdef _M_IX86
#define CDECL __cdecl
#else
#define CDECL
#endif
extern void *CDECL malloc(size_t);
extern void CDECL free(void *);
enum { FALSE_RESULT = 1, NOT_DONE = 0x80004001u, NO_INTERFACE = 0x80004002u, POINTER = 0x80004003u, OOM = 0x8007000eu,
       BAD_ARG = 0x80070057u, LIMIT = 1 << 20 };
#define METHOD(object, index, ...) ((u32(API *)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
typedef struct {
    const void *const *vt;
    u32 refs, count;
    void *items[];
} Array;
typedef struct {
    const void *const *vt;
    u32 refs, at;
    Array *array;
} Walk;
static const u32 unknown_id[4] = {0, 0, 0xc0, 0x46000000}, array_id[4] = {0xb63ea76d, 0x456f1f85, 0x15489ca1, 0x8b85fa9e},
                 walk_id[4] = {0x70629033, 0x4a28e363, 0xb70d67a5, 0xd7e60680};
static int same(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }

static u32 API add(Array *a) { return __atomic_add_fetch(&a->refs, 1, __ATOMIC_RELAXED); }
static u32 API release(Array *a) {
    u32 left = __atomic_sub_fetch(&a->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    for (u32 i = 0; i < a->count; ++i) METHOD(a->items[i], 2)(a->items[i]);
    free(a);
    return 0;
}
static u32 API query(Array *a, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!same(iid, unknown_id) && !same(iid, array_id)) return NO_INTERFACE;
    add(a);
    *out = a;
    return 0;
}
static u32 API bind(Array *a, void *context, const void *handler, const void *iid, void **out) {
    (void)a, (void)context, (void)handler, (void)iid;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
static u32 API properties(Array *a, u32 flags, const void *iid, void **out) {
    (void)a, (void)flags, (void)iid;
    return out ? *out = NULL, NOT_DONE : POINTER;
}
static u32 API attributes(Array *a, u32 how, u32 mask, u32 *out) {
    enum { ALL = 1, ANY = 2, EITHER = 3, EVERY_ITEM = 0x4000 };
    if (!out) return POINTER;
    *out = 0;
    if (!(how & EITHER) || how & ~(u32)(EITHER | EVERY_ITEM)) return BAD_ARG;
    u32 result = how & ANY || !a->count ? 0 : mask;
    for (u32 i = 0; i < a->count; ++i) {
        u32 one = 0, hr = METHOD(a->items[i], 6, u32, u32 *)(a->items[i], mask, &one);
        if (hr >> 31) return hr;
        result = how & ANY ? result | (one & mask) : result & one;
    }
    *out = result;
    return result == mask ? 0 : FALSE_RESULT;
}
static u32 API count(Array *a, u32 *out) { return out ? *out = a->count, 0 : POINTER; }
static u32 API item(Array *a, u32 index, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (index >= a->count) return BAD_ARG;
    METHOD(a->items[index], 1)(a->items[index]);
    *out = a->items[index];
    return 0;
}
static u32 make_walk(Array *a, u32 at, void **out);
static u32 API walk(Array *a, void **out) { return out ? make_walk(a, 0, out) : POINTER; }
static const void *const array_methods[] = {query, add, release, bind, properties, properties, attributes, count, item, walk};

static u32 API walk_add(Walk *w) { return __atomic_add_fetch(&w->refs, 1, __ATOMIC_RELAXED); }
static u32 API walk_release(Walk *w) {
    u32 left = __atomic_sub_fetch(&w->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) release(w->array), free(w);
    return left;
}
static u32 API walk_query(Walk *w, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!same(iid, unknown_id) && !same(iid, walk_id)) return NO_INTERFACE;
    walk_add(w);
    *out = w;
    return 0;
}
static u32 API walk_next(Walk *w, u32 wanted, void **out, u32 *got) {
    if (got) *got = 0;
    if (!out || (wanted != 1 && !got)) return POINTER;
    u32 n = 0;
    for (; n < wanted; ++n) {
        u32 at = __atomic_load_n(&w->at, __ATOMIC_RELAXED);
        while (at < w->array->count && !__atomic_compare_exchange_n(&w->at, &at, at + 1, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED)) {}
        if (at >= w->array->count) break;
        item(w->array, at, &out[n]);
    }
    if (got) *got = n;
    return n == wanted ? 0 : FALSE_RESULT;
}
static u32 API walk_skip(Walk *w, u32 n) {
    u32 at = __atomic_load_n(&w->at, __ATOMIC_RELAXED), left = w->array->count - at;
    __atomic_store_n(&w->at, at + (n < left ? n : left), __ATOMIC_RELAXED);
    return n <= left ? 0 : FALSE_RESULT;
}
static u32 API walk_reset(Walk *w) { return __atomic_store_n(&w->at, 0, __ATOMIC_RELAXED), 0; }
static u32 API walk_clone(Walk *w, void **out) {
    return out ? make_walk(w->array, __atomic_load_n(&w->at, __ATOMIC_RELAXED), out) : POINTER;
}
static const void *const walk_methods[] = {walk_query, walk_add, walk_release, walk_next, walk_skip, walk_reset, walk_clone};
static u32 make_walk(Array *a, u32 at, void **out) {
    Walk *w = malloc(sizeof *w);
    *out = w;
    if (!w) return OOM;
    add(a);
    *w = (Walk){walk_methods, 1, at, a};
    return 0;
}

u32 wxe_item_array(void *const *items, u32 n, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if ((!items && n) || n > LIMIT) return BAD_ARG;
    Array *a = malloc(sizeof *a + n * sizeof *a->items);
    if (!a) return OOM;
    a->vt = array_methods, a->refs = 1, a->count = n;
    for (u32 i = 0; i < n; ++i) {
        a->items[i] = items[i];
        METHOD(items[i], 1)(items[i]);
    }
    u32 hr = query(a, iid, out);
    release(a);
    return hr;
}
