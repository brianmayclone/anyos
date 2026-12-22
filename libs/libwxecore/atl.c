// SPDX-License-Identifier: MIT
// PE64 ATL object maps and the legacy ATL 3 module ABI.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t Hr;
typedef struct { uint8_t bytes[16]; } Guid;
typedef struct Unknown Unknown;
struct Unknown {
    const struct {
        void *query;
        unsigned (*add)(Unknown *);
        unsigned (*release)(Unknown *);
    } *v;
};
enum {
    POINTER = 0x80004003u, NO_INTERFACE = 0x80004002u,
    INVALID = 0x80070057u, NO_MEMORY = 0x8007000eu
};

typedef Hr (*Creator)(void *, const Guid *, void **, uintptr_t);
typedef struct {
    const Guid *iid;
    uintptr_t data;
    Creator create;
} Interface;
_Static_assert(sizeof(Interface) == 24, "PE64 ATL interface entry");

static int same_guid(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a->bytes[i] != b->bytes[i]) return 0;
    return 1;
}

// A simple entry encodes the interface subobject offset and the sentinel
// 1 in place of a creator. The first entry defines canonical IUnknown.
static Hr simple(void *self, uintptr_t offset, void **out) {
    Unknown *value = (Unknown *)((uintptr_t)self + offset);
    value->v->add(value);
    *out = value;
    return 0;
}

Hr AtlInternalQueryInterface(void *self, const Interface *map, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!out) return POINTER;
    *out = NULL;
    if (!self || !map || !iid) return INVALID;
    if (same_guid(iid, &unknown))
        return (uintptr_t)map->create == 1 ? simple(self, map->data, out) : NO_INTERFACE;
    for (; map->create; ++map) {
        if (map->iid && !same_guid(map->iid, iid)) continue;
        if ((uintptr_t)map->create == 1)
            return simple(self, map->data, out);
        // A blind entry (no IID) can decline a request. A named handler
        // reports its own failure. S_FALSE always means keep looking.
        void *result = NULL;
        Hr hr = map->create(self, iid, &result, map->data);
        if (!hr) {
            if (!result) return NO_INTERFACE;
            *out = result;
            return 0;
        }
        if (map->iid && (int32_t)hr < 0) return hr;
    }
    return NO_INTERFACE;
}

Unknown *AtlComPtrAssign(Unknown **slot, Unknown *value) {
    if (!slot) return NULL;
    if (value) value->v->add(value);
    Unknown *prior = *slot;
    *slot = value;
    if (prior) prior->v->release(prior);
    return value;
}

typedef struct {
    const Guid *id;
    void *update_registry, *get_factory, *create;
    Unknown *factory;
    uint32_t cookie;
    void *description, *categories;
    void (*main)(int);
} ClassEntry;
typedef void (*TermFn)(uintptr_t);
typedef struct Term Term;
struct Term { TermFn call; uintptr_t data; Term *next; };
typedef struct { uintptr_t words[5]; } Critical;
typedef struct {
    uint32_t size;
    void *instance, *resource, *type_lib, *classes;
    int32_t locks;
    void *heap;
    Critical types, windows, objects;
    uint32_t build;
    void *window_list;
    int32_t destroy_heap;
    const Guid *version;
    uint32_t heap_count;
    void **heaps;
    int32_t heap_index;
    Term *terms;
} Module;
enum { LEGACY = offsetof(Module, build), LEGACY_CLASS = offsetof(ClassEntry, categories) };
_Static_assert(LEGACY == 176 && sizeof(Module) == 240 && offsetof(Module, version) == 200,
               "PE64 ATL module layout");
_Static_assert(LEGACY_CLASS == 56 && sizeof(ClassEntry) == 72, "PE64 ATL class layout");

#define IMPORT __declspec(dllimport)
IMPORT void *GetProcessHeap(void);
IMPORT void *HeapAlloc(void *, unsigned, size_t);
IMPORT int HeapFree(void *, unsigned, void *);
IMPORT int InitializeCriticalSectionEx(Critical *, unsigned, unsigned);
IMPORT void DeleteCriticalSection(Critical *);

static int valid_module(const Module *m) {
    return m && (m->size == LEGACY || m->size == sizeof(Module) ||
                 m->size == sizeof(Module) + sizeof(void *));
}

static void visit_classes(Module *m, int starting) {
    size_t stride = m->size == LEGACY ? LEGACY_CLASS : sizeof(ClassEntry);
    for (uint8_t *p = m->classes; p; p += stride) {
        ClassEntry *entry = (ClassEntry *)p;
        if (!entry->id) break;
        if (!starting && entry->factory)
            AtlComPtrAssign(&entry->factory, NULL);
        if (m->size != LEGACY && entry->main)
            entry->main(starting);
    }
}

Hr AtlModuleInit(Module *m, void *classes, void *instance) {
    if (!valid_module(m)) return INVALID;
    m->instance = m->resource = m->type_lib = instance;
    m->classes = classes;
    m->locks = 0;
    m->heap = GetProcessHeap();
    if (!InitializeCriticalSectionEx(&m->types, 0, 0)) return NO_MEMORY;
    if (!InitializeCriticalSectionEx(&m->windows, 0, 0)) {
        DeleteCriticalSection(&m->types);
        return NO_MEMORY;
    }
    if (!InitializeCriticalSectionEx(&m->objects, 0, 0)) {
        DeleteCriticalSection(&m->windows);
        DeleteCriticalSection(&m->types);
        return NO_MEMORY;
    }
    if (m->size != LEGACY) {
        // The caller supplies the version GUID and ATL build number.
        m->window_list = NULL;
        m->destroy_heap = 0;
        m->heap_count = 0;
        m->heaps = NULL;
        m->heap_index = 0;
        m->terms = NULL;
    }
    visit_classes(m, 1);
    return 0;
}

// Registration pushes a callback without holding any lock while invoking
// user code. The old module layout has no termination list.
Hr AtlModuleAddTermFunc(Module *m, TermFn fn, uintptr_t data) {
    if (!valid_module(m) || !fn) return INVALID;
    if (m->size == LEGACY) return 0;
    Term *entry = HeapAlloc(GetProcessHeap(), 0, sizeof(*entry));
    if (!entry) return NO_MEMORY;
    entry->call = fn;
    entry->data = data;
    entry->next = __atomic_load_n(&m->terms, __ATOMIC_ACQUIRE);
    do {
        if (entry->next == (Term *)UINTPTR_MAX) {
            HeapFree(GetProcessHeap(), 0, entry);
            return INVALID;
        }
    } while (!__atomic_compare_exchange_n(&m->terms, &entry->next, entry, 0,
                                          __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE));
    return 0;
}

Hr AtlModuleTerm(Module *m) {
    if (!valid_module(m)) return INVALID;
    Term *entries = NULL;
    if (m->size != LEGACY) {
        entries = __atomic_exchange_n(&m->terms, (Term *)UINTPTR_MAX, __ATOMIC_ACQ_REL);
        if (entries == (Term *)UINTPTR_MAX) return INVALID;
    }
    visit_classes(m, 0);
    while (entries) {
        Term *next = entries->next;
        entries->call(entries->data);
        HeapFree(GetProcessHeap(), 0, entries);
        entries = next;
    }
    DeleteCriticalSection(&m->objects);
    DeleteCriticalSection(&m->windows);
    DeleteCriticalSection(&m->types);
    return 0;
}
