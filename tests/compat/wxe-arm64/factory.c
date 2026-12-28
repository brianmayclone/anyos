// SPDX-License-Identifier: MIT
// A standalone, import-free ARM64 in-process COM server. No DllMain.
#include <stdint.h>
typedef uint32_t U;
typedef struct { U word[4]; } Guid;
static const Guid cls = {{0x5d2a91e1, 0x43cf49c8, 0xf7616188, 0xe847a053}};
static const Guid probe = {{0x5d2a91e2, 0x43cf49c8, 0xf7616188, 0xe847a053}};
static const Guid unknown = {{0, 0, 0xc0, 0x46000000}};
static const Guid factory = {{1, 0, 0xc0, 0x46000000}};

typedef struct { const void *methods; U refs; } Object;
typedef struct {
    U (*query)(Object *, const Guid *, Object **);
    U (*add)(Object *);
    U (*release)(Object *);
} Unknown;
typedef struct {
    Unknown base;
    U (*create)(Object *, Object *, const Guid *, Object **);
    U (*lock)(Object *, int);
} Factory;
typedef struct {
    Unknown base;
    U (*sum)(Object *, U, U, U *);
} Probe;

static int equal(const Guid *a, const Guid *b) {
    for (U i = 0; i < 4; ++i)
        if (a->word[i] != b->word[i]) return 0;
    return 1;
}

static Object provider;
static U add(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static U release(Object *o) { return __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL); }

static U query(Object *o, const Guid *iid, Object **out) {
    if (!out) return 0x80004003;
    *out = 0;
    if (!iid || (!equal(iid, &unknown) && !equal(iid, o == &provider ? &factory : &probe)))
        return 0x80004002;
    add(o);
    *out = o;
    return 0;
}

static U sum(Object *o, U a, U b, U *out) {
    if (!out || !__atomic_load_n(&o->refs, __ATOMIC_RELAXED)) return 0x80004003;
    *out = a + b;
    return 0;
}

static U create(Object *self, Object *outer, const Guid *iid, Object **out) {
    (void)self;
    static const Probe methods = {{query, add, release}, sum};
    static Object instance = {&methods, 0};
    if (!out) return 0x80004003;
    *out = 0;
    if (outer) return 0x80040110;
    return query(&instance, iid, out);
}

static U lock(Object *self, int hold) {
    if (hold) add(self);
    else release(self);
    return 0;
}

static const Factory methods = {{query, add, release}, create, lock};
static Object provider = {&methods, 0};

__declspec(dllexport) U DllGetClassObject(const Guid *id, const Guid *iid, Object **out) {
    if (!out) return 0x80004003;
    *out = 0;
    if (!id || !equal(id, &cls)) return 0x80040111;
    return query(&provider, iid, out);
}
