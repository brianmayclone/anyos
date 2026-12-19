// SPDX-License-Identifier: MIT
// Immutable D3D11 blend states. The device owns the binding, but only
// externally held references to the state keep the device alive.
#pragma once
static const Guid blend_id = {0x75b68faa,0x347d,0x4159,{0x8f,0x45,0xa0,0x64,0x0f,0x01,0xcd,0x9a}};
typedef struct {
    unsigned enabled, src, dst, op, src_alpha, dst_alpha, op_alpha;
    uint8_t mask, padding[3];
} BlendTarget;
typedef struct { unsigned coverage, independent; BlendTarget target[8]; } BlendDesc;
_Static_assert(sizeof(BlendDesc) == 264, "D3D11_BLEND_DESC ABI");
struct Blend {
    Object base;
    D3DDevice *owner;
    Blend *next;
    BlendDesc desc;
};
static const void *const blend_methods[8];
static void state_lock(D3DDevice *d) {
    while (__atomic_exchange_n(&d->state_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void state_unlock(D3DDevice *d) {
    __atomic_store_n(&d->state_lock, 0, __ATOMIC_RELEASE);
}
static unsigned blend_add(Blend *s) {
    retain(&s->owner->base);
    return retain(&s->base);
}
static unsigned blend_drop_locked(Blend *s) {
    unsigned n = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        Blend **slot = &s->owner->blends;
        while (*slot != s) slot = &(*slot)->next;
        *slot = s->next;
        HeapFree(GetProcessHeap(), 0, s);
    }
    return n;
}
static unsigned blend_release(Blend *s) {
    D3DDevice *d = s->owner;
    state_lock(d);
    unsigned n = blend_drop_locked(s);
    state_unlock(d);
    release(&d->base);
    return n;
}
static Hr blend_query(Blend *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &d3d_child_id) && !matches(iid, &blend_id))
        return NO_INTERFACE;
    *out = s;
    blend_add(s);
    return 0;
}
static void blend_device(Blend *s, Object **out) {
    if (out) {
        *out = &s->owner->base;
        retain(*out);
    }
}
static void blend_desc(Blend *s, BlendDesc *out) { if (out) *out = s->desc; }
static const void *const blend_methods[] = {
    blend_query, blend_add, blend_release, blend_device, read_data, private_data, private_interface, blend_desc
};
static int blend_factor(unsigned v, int alpha) {
    if (v < 1 || v > 17 || (v > 11 && v < 14)) return 0;
    return !alpha || (v != 3 && v != 4 && v != 9 && v != 10 && v != 16 && v != 17);
}
static Hr make_blend(D3DDevice *d, const BlendDesc *desc, Blend **out) {
    if (out) *out = NULL;
    if (!desc) return TEX_INVALID;
    // FL 9.1 has one render target. Ignore unused slots, including any
    // uninitialized bytes, when interning equivalent state descriptions.
    if (desc->independent) return UNSUPPORTED;
    BlendTarget t = desc->target[0];
    t.enabled = !!t.enabled;
    t.padding[0] = t.padding[1] = t.padding[2] = 0;
    if ((t.mask & ~15u) || (t.enabled && (!blend_factor(t.src, 0) || !blend_factor(t.dst, 0) ||
        !blend_factor(t.src_alpha, 1) || !blend_factor(t.dst_alpha, 1) ||
        t.op < 1 || t.op > 5 || t.op_alpha < 1 || t.op_alpha > 5))) return TEX_INVALID;
    if (!out) return 1; // S_FALSE, validation only
    state_lock(d);
    unsigned count = 0;
    for (Blend *s = d->blends; s; s = s->next) {
        if (s->desc.coverage == !!desc->coverage &&
            !__builtin_memcmp(&t, &s->desc.target[0], sizeof t)) {
            blend_add(s);
            *out = s;
            state_unlock(d);
            return 0;
        }
        ++count;
    }
    if (count >= 4096) { state_unlock(d); return 0x88790001; }
    Blend *s = HeapAlloc(GetProcessHeap(), 8, sizeof(*s));
    if (!s) { state_unlock(d); return NO_MEMORY; }
    s->base = (Object){blend_methods, 1};
    s->owner = d;
    s->next = d->blends;
    s->desc.coverage = !!desc->coverage;
    for (unsigned i = 0; i < 8; ++i) s->desc.target[i] = t;
    d->blends = s;
    retain(&d->base);
    *out = s;
    state_unlock(d);
    return 0;
}
static void set_blend(Object *ctx, Blend *s, const float *factors, unsigned mask) {
    D3DDevice *d = (D3DDevice *)d3d_context_device(ctx);
    if (s && (s->base.methods != blend_methods || s->owner != d)) return;
    state_lock(d);
    if (s) retain(&s->base);
    if (d->bound) blend_drop_locked(d->bound);
    d->bound = s;
    d->sample_mask = mask;
    for (unsigned i = 0; i < 4; ++i) d->factor[i] = factors ? factors[i] : 1.0f;
    state_unlock(d);
}
static void get_blend(Object *ctx, Blend **out, float *factors, unsigned *mask) {
    D3DDevice *d = (D3DDevice *)d3d_context_device(ctx);
    state_lock(d);
    if (out) {
        *out = d->bound;
        if (*out) blend_add(*out);
    }
    if (mask) *mask = d->sample_mask;
    if (factors) __builtin_memcpy(factors, d->factor, sizeof d->factor);
    state_unlock(d);
}
// Feature level 9_1 has points, lines and triangles. Neither adjacency
// nor patch lists are supported by this device.
static void set_topology(Object *ctx, unsigned type) {
    if (type > 5) return;
    D3DDevice *d = (D3DDevice *)d3d_context_device(ctx);
    __atomic_store_n(&d->topology,type,__ATOMIC_RELEASE);
}
static void get_topology(Object *ctx, unsigned *out) {
    D3DDevice *d = (D3DDevice *)d3d_context_device(ctx);
    if (out) *out = __atomic_load_n(&d->topology,__ATOMIC_ACQUIRE);
}
static void clear_state(Object *ctx) {
    set_topology(ctx,0);
    set_blend(ctx,NULL,NULL,UINT32_MAX);
}
static void d3d_cleanup(Object *o) {
    if (o->methods != d3d_device_methods && !is_ten(o)) return;
    D3DDevice *d = (D3DDevice *)o;
    if (d->bound) blend_drop_locked(d->bound);
    dx_adapter_release(d->adapter);
}
