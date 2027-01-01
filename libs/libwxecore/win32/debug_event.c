// SPDX-License-Identifier: MIT
// The source of debug events in a process (ISystemDebugEventFire). Script
// engines, databases and debuggers report calls and queries to it, for a tool
// that collects them. There is no such tool here, so IsActive says that nobody
// listens and an event goes nowhere, as on a Windows system without one.
#include "dispatcher.h"
#ifdef _M_IX86
#define CDECL __cdecl // the unit is built for methods, which are __stdcall
#else
#define CDECL
#endif
extern void *CDECL malloc(size_t);
extern void CDECL free(void *);

enum { NO_INTERFACE = 0x80004002, POINTER = 0x80004003, FAILED = 0x80004005, NOMEM = 0x8007000e, BAD_ARG = 0x80070057,
       NO_AGGREGATION = 0x80040110 };
static const u32 id_unknown[4] = {0, 0, 0xc0, 0x46000000}, id_factory[4] = {1, 0, 0xc0, 0x46000000},
                 id_fire[4] = {0x6c736dc1, 0x11d0ab0d, 0xa000ada2, 0xe8270fc9},
                 id_class[4] = {0x6c736db1, 0x11d0bd94, 0xaa00238a, 0x108eb500};
static int same(const void *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }

typedef struct { const void *const *table; u32 references, session; } Source;
static u32 source_query(Source *s, const void *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    if (!same(id, id_unknown) && !same(id, id_fire)) return NO_INTERFACE;
    __atomic_add_fetch(&s->references, 1, __ATOMIC_RELAXED);
    *out = s;
    return 0;
}
static u32 source_add(Source *s) { return __atomic_add_fetch(&s->references, 1, __ATOMIC_RELAXED); }
static u32 source_release(Source *s) {
    u32 left = __atomic_sub_fetch(&s->references, 1, __ATOMIC_ACQ_REL);
    if (!left) free(s);
    return left;
}
// An object takes part in one session only.
static u32 source_begin(Source *s, const void *source, const u16 *name) {
    if (!source || !name) return BAD_ARG;
    return __atomic_exchange_n(&s->session, 1, __ATOMIC_ACQ_REL) ? FAILED : 0;
}
static u32 source_end(Source *s) { return __atomic_exchange_n(&s->session, 0, __ATOMIC_ACQ_REL) ? 0 : FAILED; }
static u32 source_active(Source *s) { return (void)s, 1; } // S_FALSE
static u32 source_fire(Source *s, const void *event, int count, const u32 *keys, const uintptr_t *values, const u32 *types,
                       u32 time_low, int time_high, u32 flags) {
    (void)s, (void)time_low, (void)time_high, (void)flags;
    return !event || count < 0 || (count && (!keys || !values || !types)) ? BAD_ARG : 0;
}

static u32 factory_query(void *s, const void *id, void **out) {
    if (!out) return POINTER;
    *out = id && (same(id, id_unknown) || same(id, id_factory)) ? s : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 factory_keep(void *s) { return (void)s, 1; }
static u32 factory_create(void *f, void *outer, const void *id, void **out) {
    static const void *const table[] = {source_query, source_add, source_release, source_begin,
                                        source_end, source_active, source_fire};
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    Source *s = malloc(sizeof *s);
    if (!s) return NOMEM;
    *s = (Source){table, 1, 0};
    u32 hr = source_query(s, id, out);
    source_release(s);
    return hr;
}
static u32 factory_lock(void *s, int lock) { return (void)s, (void)lock, 0; }
int CDECL wxe_debug_event_class(const void *id) { return same(id, id_class); }
u32 CDECL wxe_debug_event_factory(const void *id, void **out) {
    static const void *const table[] = {factory_query, factory_keep, factory_keep, factory_create, factory_lock};
    static const void *const *const object = table;
    return factory_query((void *)&object, id, out);
}
