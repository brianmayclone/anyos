// SPDX-License-Identifier: MIT
// COM class of the internet security manager. urls.c holds the object that
// CoInternetCreateSecurityManager and this factory hand out.
#include "dispatcher.h"
#include "url_zones.h"

typedef struct { uint8_t bytes[16]; } Guid;
typedef struct Object { const struct { u32 (__stdcall *query)(struct Object *, const Guid *, void **);
                                       u32 (__stdcall *add)(struct Object *);
                                       u32 (__stdcall *release)(struct Object *); } *v; } Object;
u32 __stdcall CoInternetCreateSecurityManager(void *, Object **, u32);

enum { BAD_POINTER = 0x80004003u, NO_INTERFACE = 0x80004002u, NO_AGGREGATION = 0x80040110u };

static const Guid class_id = {{0x94, 0x2d, 0x8a, 0x7b, 0xc9, 0x0a, 0xd1, 0x11, 0x89, 0x6c, 0, 0xc0, 0x4f, 0xb6, 0xbf, 0xc4}};
static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}}, class_factory = {{1, [8] = 0xc0, [15] = 0x46}};

static int same(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a->bytes[i] != b->bytes[i]) return 0;
    return 1;
}

static u32 __stdcall factory_query(void *self, const Guid *iid, void **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (!iid || (!same(iid, &unknown) && !same(iid, &class_factory))) return NO_INTERFACE;
    *out = self;
    return 0;
}
static u32 __stdcall factory_keep(void *self) { return (void)self, 1; } // lives as long as the process
static u32 __stdcall factory_create(void *self, void *outer, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    Object *manager;
    u32 hr = CoInternetCreateSecurityManager(NULL, &manager, 0);
    if (hr) return hr;
    hr = manager->v->query(manager, iid, out);
    manager->v->release(manager);
    return hr;
}
static u32 __stdcall factory_lock(void *self, int lock) { return (void)self, (void)lock, 0; }

int wxe_zones_class(const void *id) { return same(id, &class_id); }
u32 wxe_zones_factory(const void *iid, void **out) {
    static const void *const methods[] = {factory_query, factory_keep, factory_keep, factory_create, factory_lock};
    static const void *const *factory = methods;
    return factory_query(&factory, iid, out);
}
