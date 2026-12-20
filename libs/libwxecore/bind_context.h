// SPDX-License-Identifier: MIT
// Local IBindCtx. Keep registered parameters separate from bound objects.
// Entries own one COM reference. Pin entries while calling application AddRef
// so concurrent replacement and reentrant callbacks need no lock across COM.
typedef struct BindEntry {
    struct BindEntry *next;
    Object *object;
    uint32_t refs;
    uint16_t name[];
} BindEntry;
typedef struct {
    uint32_t size, flags, mode, deadline, tracking, context, locale;
    void *server, *window;
} BindOptions;
typedef struct {
    const void *const *vt;
    uint32_t refs;
    BindOptions options;
    BindEntry *bound, *params;
} BindContext;

static void bind_drop(BindEntry *e) {
    if (!__atomic_sub_fetch(&e->refs, 1, __ATOMIC_ACQ_REL)) {
        e->object->vt->release(e->object);
        free(e);
    }
}
static uint32_t API bind_add(BindContext *ctx) {
    return __atomic_add_fetch(&ctx->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API bind_query(BindContext *ctx, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    Guid id = {{0,0,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46}};
    if (iid->bytes[0] == 0x0e) id.bytes[0] = 0x0e;
    if (!equal_id(iid, &id)) return 0x80004002u;
    *out = ctx;
    bind_add(ctx);
    return 0;
}
static void bind_clear(BindEntry **list) {
    enter();
    BindEntry *e = *list;
    *list = NULL;
    leave();
    while (e) {
        BindEntry *next = e->next;
        bind_drop(e);
        e = next;
    }
}
static uint32_t API bind_release(BindContext *ctx) {
    uint32_t refs = __atomic_sub_fetch(&ctx->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        bind_clear(&ctx->bound);
        bind_clear(&ctx->params);
        free(ctx);
    }
    return refs;
}
static uint32_t API bind_release_bound(BindContext *ctx) {
    bind_clear(&ctx->bound);
    return 0;
}
static BindEntry **bind_lookup(BindContext *ctx, const uint16_t *name) {
    BindEntry **p = &ctx->params;
    while (*p) {
        size_t i = 0;
        while (name[i] && name[i] == (*p)->name[i]) ++i;
        if (name[i] == (*p)->name[i]) break;
        p = &(*p)->next;
    }
    return p;
}
static uint32_t bind_insert(BindContext *ctx, const uint16_t *name, Object *obj) {
    if (!obj) return INVALID_ARG;
    size_t n = 0;
    if (name) while (name[n]) if (++n > 32767) return INVALID_ARG;
    BindEntry *e = malloc(sizeof *e + (n + 1) * 2);
    if (!e) return 0x8007000eu;
    e->refs = 1;
    e->object = obj;
    if (name) __builtin_memcpy(e->name, name, (n + 1) * 2);
    obj->vt->add_ref(obj);
    enter();
    BindEntry **slot = name ? bind_lookup(ctx, e->name) : &ctx->bound;
    BindEntry *old = name ? *slot : NULL;
    e->next = old ? old->next : *slot;
    *slot = e;
    leave();
    if (old) bind_drop(old);
    return 0;
}
static uint32_t API bind_bound(BindContext *ctx, Object *obj) {
    return bind_insert(ctx, NULL, obj);
}
static uint32_t API bind_revoke(BindContext *ctx, Object *obj) {
    if (!obj) return INVALID_ARG;
    enter();
    BindEntry **slot = &ctx->bound;
    while (*slot && (*slot)->object != obj) slot = &(*slot)->next;
    BindEntry *e = *slot;
    if (e) *slot = e->next;
    leave();
    if (!e) return 0x800401e9u; // MK_E_NOTBOUND
    bind_drop(e);
    return 0;
}
static int bind_size(uint32_t n) {
    return n == 16 || n == offsetof(BindOptions, window) || n == sizeof(BindOptions);
}
static uint32_t API bind_set(BindContext *ctx, const BindOptions *o) {
    if (!o || !bind_size(o->size)) return INVALID_ARG;
    if (o->size > 16 && o->server) return NOT_IMPL;
    enter();
    __builtin_memcpy(&ctx->options, o, o->size);
    leave();
    return 0;
}
static uint32_t API bind_get(BindContext *ctx, BindOptions *o) {
    if (!o || !bind_size(o->size)) return INVALID_ARG;
    uint32_t n = o->size;
    enter();
    __builtin_memcpy(o, &ctx->options, n);
    leave();
    o->size = n;
    return 0;
}
static uint32_t API bind_table(BindContext *ctx, void **out) {
    (void)ctx;
    return GetRunningObjectTable(0, out);
}
static uint32_t API bind_register(BindContext *ctx, const uint16_t *key, Object *obj) {
    return key ? bind_insert(ctx, key, obj) : INVALID_ARG;
}
static uint32_t API bind_param(BindContext *ctx, const uint16_t *key, Object **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!key) return INVALID_ARG;
    enter();
    BindEntry *e = *bind_lookup(ctx, key);
    if (e) __atomic_add_fetch(&e->refs, 1, __ATOMIC_RELAXED);
    leave();
    if (!e) return 0x80004005u;
    e->object->vt->add_ref(e->object);
    *out = e->object;
    bind_drop(e);
    return 0;
}
static uint32_t API bind_enum(BindContext *ctx, void **out) {
    (void)ctx;
    if (!out) return BAD_PTR;
    *out = NULL;
    return NOT_IMPL;
}
static uint32_t API bind_remove(BindContext *ctx, const uint16_t *key) {
    if (!key) return INVALID_ARG;
    enter();
    BindEntry **slot = bind_lookup(ctx, key);
    BindEntry *e = *slot;
    if (e) *slot = e->next;
    leave();
    if (!e) return 0x80004005u;
    bind_drop(e);
    return 0;
}
uint32_t WIN(CreateBindCtx, 8) CreateBindCtx(uint32_t reserved, void **out) {
    static const void *const methods[] = {
        bind_query, bind_add, bind_release, bind_bound, bind_revoke, bind_release_bound,
        bind_set, bind_get, bind_table, bind_register, bind_param, bind_enum, bind_remove
    };
    if (!out) return BAD_PTR;
    *out = NULL;
    if (reserved) return INVALID_ARG;
    BindContext *ctx = malloc(sizeof *ctx);
    if (!ctx) return 0x8007000eu;
    *ctx = (BindContext){.vt = methods, .refs = 1,
                         .options = {.size = 16, .mode = 2, .context = 21}};
    *out = ctx;
    return 0;
}
