// SPDX-License-Identifier: MIT
// 2D textures and their embedded mip surfaces share one allocation.
typedef struct Texture Texture;
typedef struct {
    Object base;
    Texture *parent;
    u32 w, h, pitch, locked;
    u8 *data;
} Mip;
struct Texture {
    Object base;
    u32 fmt, pool, count, holds, lod;
    Mip levels[14];
};
static void *const texture_vt[22], *const mip_vt[17];

static u32 tex_unit(u32 fmt) {
    switch (fmt) {
    case 21:
    case 22:
        return 4;
    case 23:
    case 24:
    case 25:
    case 26:
        return 2;
    case 28:
    case 50:
        return 1;
    case 0x31545844:
        return 8;
    case 0x33545844:
    case 0x35545844:
        return 16;
    default:
        return 0;
    }
}
static Texture *as_texture(Object *o) {
    return o->vt == texture_vt ? (Texture *)o : ((Mip *)o)->parent;
}
// External references retain the device. Stage bindings retain only storage.
static u32 CALL tex_add(Object *o) {
    GUARD(o->owner);
    retain(&o->owner->base);
    ++as_texture(o)->holds;
    if (!as_texture(o)->pool) ++o->owner->explicit_count;
    return ++o->refs;
}
static void tex_drop(Texture *t) {
    if (t && !--t->holds)
        free(t);
}
static u32 CALL tex_release(Object *o) {
    Device *d = o->owner;
    enter_device(d);
    u32 refs = --o->refs;
    if (!as_texture(o)->pool) --d->explicit_count;
    tex_drop(as_texture(o));
    leave_device(&d);
    release(&d->base);
    return refs;
}
static void clear_textures(Device *d) {
    for (u32 i = 0; i < 8; i++) {
        tex_drop(d->textures[i]);
        d->textures[i] = NULL;
    }
}
static u32 CALL tex_query(Object *o, const u32 *iid, Object **out) {
    static const u32 ids[][4] = {{0, 0, 0xc0, 0x46000000},
                                 {0x05eec05d, 0x43628f7d, 0xbad199b9, 0x04c757f3},
                                 {0x0cfbaf3a, 0x429a9ff6, 0x79a2b399, 0x9bb8f86a},
                                 {0x580ca87e, 0x4d541d3c, 0xd3b71d99, 0xce98c2e3},
                                 {0x85c31227, 0x4f003de5, 0x1af13a9b, 0xb5188cc3}};
    if (!iid || !out)
        return 0x80004003;
    *out = NULL;
    for (u32 i = 0; i < 5; i++) {
        if (i >= 2 && ((i == 2) != (o->vt == mip_vt)))
            continue;
        if (!__builtin_memcmp(iid, ids[i], 16)) {
            tex_add(o);
            *out = o;
            return 0;
        }
    }
    return 0x80004002;
}
static u32 CALL container(Mip *m, const u32 *iid, Object **out) {
    return tex_query(&m->parent->base, iid, out);
}
static u32 CALL mip_desc(Mip *m, u32 *out) {
    if (!out)
        return INVALID;
    u32 desc[] = {m->parent->fmt, 1, 0, m->parent->pool, 0, 0, m->w, m->h};
    __builtin_memcpy(out, desc, sizeof desc);
    return 0;
}
static u32 CALL mip_lock(Mip *m, Locked *out, const Rect *r, u32 flags) {
    GUARD(m->base.owner);
    if (!out || m->locked || !m->parent->pool || (flags & ~0xc810u))
        return INVALID;
    u32 unit = tex_unit(m->parent->fmt), block = unit >= 8 ? 4 : 1;
    u8 *data = m->data;
    if (r) {
        if (r->l < 0 || r->t < 0 || r->l >= r->r || r->t >= r->b || (u32)r->r > m->w ||
            (u32)r->b > m->h || r->l % block || r->t % block ||
            (r->r % block && (u32)r->r != m->w) || (r->b % block && (u32)r->b != m->h))
            return INVALID;
        data += r->t / block * m->pitch + r->l / block * unit;
    }
    m->locked = 1;
    *out = (Locked){m->pitch, data};
    return 0;
}
static u32 CALL mip_unlock(Mip *m) {
    GUARD(m->base.owner);
    if (!m->locked)
        return INVALID;
    m->locked = 0;
    return 0;
}
static u32 CALL tex_lock(Texture *t, u32 i, Locked *out, const Rect *r, u32 flags) {
    return i < t->count ? mip_lock(&t->levels[i], out, r, flags) : INVALID;
}
static u32 CALL tex_unlock(Texture *t, u32 i) {
    return i < t->count ? mip_unlock(&t->levels[i]) : INVALID;
}
static u32 CALL tex_desc(Texture *t, u32 i, u32 *out) {
    return i < t->count ? mip_desc(&t->levels[i], out) : INVALID;
}
static u32 CALL tex_surface(Texture *t, u32 i, Object **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (i >= t->count)
        return INVALID;
    *out = &t->levels[i].base;
    tex_add(*out);
    return 0;
}
static u32 CALL tex_count(Texture *t) { return t->count; }
static u32 CALL tex_type(Texture *t) {
    (void)t;
    return 3;
}
static u32 CALL tex_set_lod(Texture *t, u32 lod) {
    GUARD(t->base.owner);
    u32 old = t->lod;
    if (t->pool == 1)
        t->lod = lod < t->count ? lod : t->count - 1;
    return old;
}
static u32 CALL tex_lod(Texture *t) {
    GUARD(t->base.owner);
    return t->lod;
}
static void *const texture_vt[22] = {
    tex_query, tex_add,  tex_release, get_device,  no5,        no4,       no2, zero2,
    zero1,     zero1,    tex_type,    tex_set_lod, tex_lod,    tex_count, no2, zero1,
    zero1,     tex_desc, tex_surface, tex_lock,    tex_unlock, zero2};
static void *const mip_vt[17] = {tex_query, tex_add,  tex_release, get_device, no5, no4,
                                 no2,       zero2,    zero1,       zero1,      one, container,
                                 mip_desc,  mip_lock, mip_unlock,  no2,        no2};
static u32 CALL create_texture(Device *d, u32 w, u32 h, u32 count, u32 usage, u32 fmt, u32 pool,
                               Object **out, void *shared) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (!w || !h || w > 8192 || h > 8192 || pool > 3)
        return INVALID;
    u32 unit = tex_unit(fmt), block = unit >= 8 ? 4 : 1;
    if (w % block || h % block) return INVALID;
    if (!unit || usage || shared)
        return UNAVAILABLE;
    // At most 14 levels, 4 bytes per pixel, under 342 MiB including padding.
    u32 max = 0;
    for (u32 n = w | h; n; n >>= 1)
        max++;
    if (count > max)
        return INVALID;
    if (!count)
        count = max;
    Texture layout = {.base = {texture_vt, 0, d}, .fmt = fmt, .pool = pool, .count = count};
    u32 size = sizeof(Texture);
    for (u32 i = 0; i < count; i++) {
        u32 pitch = (((w + block - 1) / block * unit) + 3) & ~3u;
        layout.levels[i] = (Mip){.base = {mip_vt, 0, d}, .w = w, .h = h, .pitch = pitch};
        size += pitch * ((h + block - 1) / block);
        if (w > 1)
            w >>= 1;
        if (h > 1)
            h >>= 1;
    }
    Texture *t = malloc(size);
    if (!t)
        return OOM;
    *t = layout;
    u8 *ptr = (u8 *)(t + 1);
    __builtin_memset(ptr, 0, size - sizeof(Texture));
    for (u32 i = 0; i < count; i++) {
        Mip *m = &t->levels[i];
        m->parent = t;
        m->data = ptr;
        ptr += m->pitch * ((m->h + block - 1) / block);
    }
    tex_add(&t->base);
    *out = &t->base;
    return 0;
}
static u32 CALL get_texture(Device *d, u32 stage, Object **out) {
    GUARD(d);
    if (!out || stage >= 8)
        return INVALID;
    *out = (Object *)d->textures[stage];
    if (*out)
        tex_add(*out);
    return 0;
}
static u32 CALL set_texture(Device *d, u32 stage, Object *o) {
    GUARD(d);
    if (stage >= 8)
        return INVALID;
    if (o) {
        if (o->vt != texture_vt || o->owner != d || ((Texture *)o)->pool > 1)
            return INVALID;
        ++((Texture *)o)->holds;
    }
    tex_drop(d->textures[stage]);
    d->textures[stage] = (Texture *)o;
    return 0;
}
