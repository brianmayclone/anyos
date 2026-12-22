// SPDX-License-Identifier: MIT
// DirectPlay PAST COM provider. No mapping server is available on WXE.
// This module has its own export namespace and does not expose core ordinals.
typedef struct {
    const void *const *vt;
    u32 refs, ready;
} Past;
static u32 past_live, past_locks;
static const u32 past_unknown[] = {0, 0, 0xc0, 0x46000000};
static const u32 past_factory[] = {1, 0, 0xc0, 0x46000000};
static const u32 past_iid[] = {0x154940b6, 0x4a2f2278, 0xa99b0191, 0x03f631f4};
static const u32 past_cls[] = {0x963ab779, 0x477c16a1, 0x5ecb6da3, 0xf7381971};
static int past_equal(const u32 *a, const u32 *b) {
    return a && a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}
static const void *const past_class_vt[5];
static u32 __stdcall past_add(Past *p) { return __sync_add_and_fetch(&p->refs, 1); }
static u32 __stdcall past_drop(Past *p) {
    u32 n = __sync_sub_and_fetch(&p->refs, 1);
    if (!n) {
        free(p);
        __sync_sub_and_fetch(&past_live, 1);
    }
    return n;
}
static u32 __stdcall past_query(Past *p, const u32 *iid, Past **out) {
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!past_equal(iid, past_unknown) && !past_equal(iid, p->vt == past_class_vt ? past_factory : past_iid))
        return 0x80004002;
    past_add(p);
    *out = p;
    return 0;
}
static u32 past_new(const void *const *vt, const u32 *iid, Past **out) {
    Past *p = malloc(sizeof(*p));
    if (!p)
        return 0x8007000e;
    *p = (Past){vt, 1, 0};
    __sync_add_and_fetch(&past_live, 1);
    u32 hr = past_query(p, iid, out);
    past_drop(p);
    return hr;
}
static u32 __stdcall past_init(Past *p, u32 flags) {
    if (flags & ~3u)
        return 0x8015f030;
    return __sync_lock_test_and_set(&p->ready, 1) ? 0x8015f010 : 0;
}
static u32 __stdcall past_close(Past *p, u32 flags) {
    if (flags)
        return 0x8015f030;
    return __sync_lock_test_and_set(&p->ready, 0) ? 0 : 0x8015f070;
}
static u32 __stdcall past_caps(Past *p, u32 *c, u32 flags) {
    if (!c)
        return 0x80004003;
    if (c[0] != 20)
        return 0x80070057;
    if (flags & ~1u)
        return 0x8015f030;
    if (!__atomic_load_n(&p->ready, __ATOMIC_ACQUIRE))
        return 0x8015f070;
    c[1] = c[2] = c[3] = 0;
    c[4] = 60000;
    return 0;
}
static u32 past_offline(Past *p) {
    return __atomic_load_n(&p->ready, __ATOMIC_ACQUIRE) ? 0x8015f0a0 : 0x8015f070;
}
static u32 __stdcall past_register(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused)),
                                   u32 c __attribute__((unused)), u32 d __attribute__((unused)), u32 *h,
                                   u32 flags __attribute__((unused))) {
    if (!h)
        return 0x80004003;
    *h = 0;
    return past_offline(p);
}
// Keep separate stdcall stack sizes for unavailable network operations.
static u32 __stdcall past_two(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused))) {
    return past_offline(p);
}
static u32 __stdcall past_three(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused)),
                                u32 c __attribute__((unused))) {
    return past_offline(p);
}
static u32 __stdcall past_four(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused)),
                               u32 c __attribute__((unused)), u32 d __attribute__((unused))) {
    return past_offline(p);
}
static u32 __stdcall past_five(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused)),
                               u32 c __attribute__((unused)), u32 d __attribute__((unused)),
                               u32 e __attribute__((unused))) {
    return past_offline(p);
}
static u32 __stdcall past_six(Past *p, u32 a __attribute__((unused)), u32 b __attribute__((unused)),
                              u32 c __attribute__((unused)), u32 d __attribute__((unused)),
                              u32 e __attribute__((unused)), u32 f __attribute__((unused))) {
    return past_offline(p);
}
static const void *const past_vt[] = {past_query, past_add,      past_drop, past_init, past_close,
                                      past_caps,  past_register, past_six,  past_two,  past_five,
                                      past_two,   past_four,     past_three};
static u32 __stdcall past_create(Past *p, void *outer, const u32 *iid, Past **out) {
    (void)p;
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (outer)
        return 0x80040110;
    return past_new(past_vt, iid, out);
}
static u32 __stdcall past_lock(Past *p, u32 lock) {
    (void)p;
    if (lock)
        __sync_add_and_fetch(&past_locks, 1);
    else
        for (;;) {
            u32 n = __atomic_load_n(&past_locks, __ATOMIC_RELAXED);
            if (!n)
                return 0x8000ffff;
            if (__sync_bool_compare_and_swap(&past_locks, n, n - 1))
                break;
        }
    return 0;
}
static const void *const past_class_vt[] = {past_query, past_add, past_drop, past_create, past_lock};
static u32 __stdcall past_get(const u32 *cls, const u32 *iid, Past **out) {
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!past_equal(cls, past_cls))
        return 0x80040111;
    return past_new(past_class_vt, iid, out);
}
static u32 __stdcall past_unload(void) {
    return __atomic_load_n(&past_live, __ATOMIC_ACQUIRE) || __atomic_load_n(&past_locks, __ATOMIC_ACQUIRE);
}
