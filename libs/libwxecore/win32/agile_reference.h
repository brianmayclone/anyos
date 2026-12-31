// SPDX-License-Identifier: MIT
// RoGetAgileReference: an interface that any apartment can ask for again and
// again. It is an entry in the table of com_stream.h that stays until the
// last reference to this object goes.
typedef struct {
    const void *const *vt;
    uint32_t refs;
    Guid key;
} AgileReference;

static uint32_t API agile_add(AgileReference *r) { return __atomic_add_fetch(&r->refs, 1, __ATOMIC_RELAXED); }
static uint32_t API agile_release(AgileReference *r) {
    uint32_t refs = __atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        marshal_revoke(&r->key);
        free(r);
    }
    return refs;
}
static uint32_t API agile_query(AgileReference *r, const Guid *iid, void **out) {
    static const Guid known[] = {
        {{[8] = 0xc0, [15] = 0x46}}, // IUnknown
        {{0x43, 0x6a, 0x3f, 0xc0, 0xa4, 0x65, 0x18, 0x98, 0x98, 0x7e, 0xe0, 0xb8, 0x10, 0xd2, 0xa6, 0xf2}}, // IAgileReference
        {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, // IAgileObject
    };
    if (!out) return BAD_PTR;
    *out = NULL;
    for (unsigned i = 0; iid && i < 3; ++i)
        if (equal_id(iid, &known[i])) {
            agile_add(r);
            *out = r;
            return 0;
        }
    return iid ? 0x80004002u : INVALID_ARG;
}
static uint32_t API agile_resolve(AgileReference *r, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    return iid ? marshal_get(&r->key, iid, out) : INVALID_ARG;
}

uint32_t WIN(RoGetAgileReference, 16)
RoGetAgileReference(uint32_t options, const Guid *iid, Object *obj, void **out) {
    static const void *const methods[] = {agile_query, agile_add, agile_release, agile_resolve};
    static const Guid no_marshal = {{0x1b, 0x69, 0xc8, 0xec, 0xdb, 0xc1, 0xc0, 0x4d,
                                     0x85, 0x5e, 0x65, 0xf6, 0xc5, 0x51, 0xaf, 0x49}}; // INoMarshal
    if (!out) return BAD_PTR;
    *out = NULL;
    // 1 asks to delay the work until the first use, which nobody can tell.
    if (options > 1 || !iid || !obj) return INVALID_ARG;
    void *refuses = NULL;
    if (!obj->vt->query(obj, &no_marshal, &refuses) && refuses) {
        ((Object *)refuses)->vt->release(refuses);
        return 0x80004021u; // CO_E_NOT_SUPPORTED
    }
    AgileReference *r = malloc(sizeof *r);
    if (!r) return 0x8007000eu;
    r->vt = methods;
    r->refs = 1;
    uint32_t hr = marshal_put(iid, obj, 1, &r->key);
    if (hr) free(r);
    else *out = r;
    return hr;
}
