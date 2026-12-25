// SPDX-License-Identifier: MIT
// ID2D1DrawingStateBlock and ID2D1DrawingStateBlock1 share one identity.
typedef struct {
    unsigned aa, text_aa;
    uint64_t tags[2];
    Matrix matrix;
} StateDesc;
typedef struct { StateDesc base; unsigned blend, units; } StateDesc1;
typedef struct { Object base; StateDesc1 desc; Object *params; } StateBlock;
_Static_assert(sizeof(StateDesc) == 48 && sizeof(StateDesc1) == 56, "D2D drawing state ABI");
static const void *const state_methods[10];

static Hr state_query(Object *o, const Guid *iid, void **out) {
    static const Guid id = {0x28506e39,0xebf6,0x46a1,{0xbb,0x47,0xfd,0x85,0x56,0x5a,0xb9,0x57}};
    static const Guid id1 = {0x689f1f85,0xc72e,0x4e33,{0x8f,0x19,0x85,0x75,0x4e,0xfd,0x5a,0xce}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &resource) &&
        !same(iid, &id) && !same(iid, &id1)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned state_release(StateBlock *s) {
    unsigned refs = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        if (s->params) ((unsigned (*)(Object *))s->params->methods[2])(s->params);
        release(&s->base.owner->base);
        HeapFree(GetProcessHeap(), 0, s);
    }
    return refs;
}
static void state_desc(StateBlock *s, StateDesc *out) {
    LOCK(s->base.owner);
    if (out) *out = s->desc.base;
}
static void state_set_desc(StateBlock *s, const StateDesc *in) {
    LOCK(s->base.owner);
    if (in) s->desc.base = *in;
}
static void state_desc1(StateBlock *s, StateDesc1 *out) {
    LOCK(s->base.owner);
    if (out) *out = s->desc;
}
static void state_set_desc1(StateBlock *s, const StateDesc1 *in) {
    LOCK(s->base.owner);
    if (in) s->desc = *in;
}
static void state_set_params(StateBlock *s, Object *params) {
    LOCK(s->base.owner);
    if (params) ((unsigned (*)(Object *))params->methods[1])(params);
    Object *old = s->params;
    s->params = params;
    if (old) ((unsigned (*)(Object *))old->methods[2])(old);
}
static void state_params(StateBlock *s, Object **out) {
    LOCK(s->base.owner);
    if (!out) return;
    if (s->params) ((unsigned (*)(Object *))s->params->methods[1])(s->params);
    *out = s->params;
}
static const void *const state_methods[] = {
    state_query, retain, state_release, get_factory, state_desc, state_set_desc,
    state_set_params, state_params, state_desc1, state_set_desc1
};
static Hr create_state1(Factory *f, const StateDesc1 *desc, Object *params, StateBlock **out) {
    if (!out) return POINTER;
    *out = NULL;
    StateBlock *s = create(f, state_methods, sizeof *s);
    if (!s) return NO_MEMORY;
    if (desc) s->desc = *desc;
    else s->desc.base.matrix = identity;
    state_set_params(s, params);
    *out = s;
    return 0;
}
static Hr create_state(Factory *f, const StateDesc *desc, Object *params, StateBlock **out) {
    StateDesc1 full = {0};
    if (desc) full.base = *desc;
    return create_state1(f, desc ? &full : NULL, params, out);
}
static int state_valid(Target *t, StateBlock *s) {
    if (!s || s->base.methods != state_methods || s->base.owner != t->base.owner) {
        fail(t, WRONG_DOMAIN);
        return 0;
    }
    return 1;
}
static void save_state(Target *t, StateBlock *s) {
    LOCK(t->base.owner);
    if (!state_valid(t, s)) return;
    s->desc = (StateDesc1){.base = {t->aa, t->text_aa, {t->tags[0], t->tags[1]}, t->matrix},
                            .blend = t->blend, .units = t->units};
    state_set_params(s, t->text_params);
}
static void restore_state(Target *t, StateBlock *s) {
    LOCK(t->base.owner);
    if (!state_valid(t, s)) return;
    if (s->desc.blend >= BLEND_MODES || s->desc.units > 1) { fail(t, BAD_ARG); return; }
    StateDesc *d = &s->desc.base;
    t->units = s->desc.units;
    t->blend = s->desc.blend;
    t->aa = d->aa;
    t->text_aa = d->text_aa;
    t->tags[0] = d->tags[0];
    t->tags[1] = d->tags[1];
    t->matrix = d->matrix;
    text_params(t, s->params);
}
