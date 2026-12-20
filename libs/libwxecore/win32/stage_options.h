// SPDX-License-Identifier: MIT
// Per-instance WinRT staging preferences only. Activation never starts a
// deployment. The package inventory remains read-only.
typedef struct {
    Object base;
    u32 stub;
    u8 dev, force, all, required, inplace;
} StageOptions;
static u32 __stdcall create_stage(Object *factory, void **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    StageOptions *s = malloc(sizeof *s);
    if (!s) return NOMEM;
    *s = (StageOptions){.base = {methods(STAGE_OPTIONS), 1, STAGE_OPTIONS, NULL, NULL}};
    *out = s;
    return 0;
}
static u32 __stdcall stage_null(StageOptions *s, void **out) {
    (void)s;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
static u32 __stdcall stage_set_null(StageOptions *s, void *value) {
    (void)s;
    return value ? NOT_IMPL : 0;
}
static u32 __stdcall stage_stub(StageOptions *s, u32 *out) {
    if (!out) return POINTER;
    *out = __atomic_load_n(&s->stub, __ATOMIC_RELAXED);
    return 0;
}
static u32 __stdcall stage_set_stub(StageOptions *s, u32 value) {
    if (value > 3) return BAD_ARG;
    __atomic_store_n(&s->stub, value, __ATOMIC_RELAXED);
    return 0;
}
#define STAGE_FLAG(field) \
    static u32 __stdcall stage_##field(StageOptions *s, u8 *out) { \
        if (!out) return POINTER; \
        *out = __atomic_load_n(&s->field, __ATOMIC_RELAXED); \
        return 0; \
    } \
    static u32 __stdcall stage_set_##field(StageOptions *s, u8 value) { \
        __atomic_store_n(&s->field, !!value, __ATOMIC_RELAXED); \
        return 0; \
    }
STAGE_FLAG(dev)
STAGE_FLAG(force)
STAGE_FLAG(all)
STAGE_FLAG(required)
STAGE_FLAG(inplace)
#undef STAGE_FLAG
static u32 __stdcall stage_unsigned(StageOptions *s, u8 *out) {
    (void)s;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall stage_set_unsigned(StageOptions *s, u8 value) {
    (void)s;
    return value ? NOT_IMPL : 0;
}
