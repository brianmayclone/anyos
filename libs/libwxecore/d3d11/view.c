// SPDX-License-Identifier: MIT
#include "view.h"

static const Guid tex_view_id = {0x839d1216,0xbb2e,0x412b,{0xb7,0xf4,0xa9,0xdb,0xeb,0xe0,0x8e,0xd1}};
static const Guid tex_srv_id = {0xb0e06fe0,0x8192,0x4e1a,{0xb1,0xca,0x36,0xd7,0x41,0x47,0x10,0xb2}};
static const Guid tex_rtv_id = {0xdfdba067,0x0b8d,0x4865,{0x87,0x5b,0xd7,0xb4,0x51,0x6c,0xc1,0x64}};
static const void *const tex_srv_methods[9];

static Hr tex_view_query(D3DView *v, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (is_ten(v->texture->device)) {
        static const Guid view = {0xc902b03f,0x60a7,0x49ba,{0x99,0x36,0x2a,0x3a,0xb3,0x7a,0x7e,0x33}};
        if (!guid_equal(iid, &iid_unknown) && !ten_iid(iid, 0) && !guid_equal(iid, &view) &&
            !ten_iid(iid, v->base.methods == tex_srv_methods ? 7 : 8))
            return NO_INTERFACE;
    } else if (!guid_equal(iid, &iid_unknown) && !guid_equal(iid, &d3d_child_id) &&
        !guid_equal(iid, &tex_view_id) &&
        !guid_equal(iid, v->base.methods == tex_srv_methods ? &tex_srv_id : &tex_rtv_id))
        return NO_INTERFACE;
    com_retain(&v->base);
    *out = v;
    return 0;
}
static unsigned tex_view_release(D3DView *v) {
    unsigned refs = __atomic_sub_fetch(&v->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        tex_release(v->texture);
        HeapFree(GetProcessHeap(), 0, v);
    }
    return refs;
}
static void tex_view_device(D3DView *v, Object **out) { tex_device(v->texture, out); }
static void tex_view_resource(D3DView *v, D3DTexture **out) {
    if (out) {
        com_retain(&v->texture->base);
        *out = v->texture;
    }
}
static void tex_view_desc(D3DView *v, D3DViewDesc *out) {
    if (out) *out = (D3DViewDesc){v->texture->desc.format, 4, 0, 0, 0};
}
const void *const tex_view_methods[] = {
    tex_view_query, com_retain, tex_view_release, tex_view_device, com_get_data, com_set_data,
    com_set_interface, tex_view_resource, tex_view_desc
};

static void tex_srv_desc(D3DView *v, ShaderViewDesc *out) {
    if (out) *out = (ShaderViewDesc){v->texture->desc.format, 4, 0, 1, {0, 0}};
}
static const void *const tex_srv_methods[] = {
    tex_view_query, com_retain, tex_view_release, tex_view_device, com_get_data, com_set_data,
    com_set_interface, tex_view_resource, tex_srv_desc
};

static Hr make_texture_view(D3DTexture *t, const void *const *methods, void **out) {
    if (!out) return 1;
    D3DView *v = HeapAlloc(GetProcessHeap(), 0, sizeof(*v));
    if (!v) return NO_MEMORY;
    v->base = (Object){methods, 1};
    v->texture = t;
    com_retain(&t->base);
    *out = v;
    return 0;
}

Hr d3d_rtv(Object *device, void *resource, const D3DViewDesc *d, void **out) {
    if (out) *out = NULL;
    D3DTexture *t = resource;
    if (!tex_owned(t, device) || !(t->desc.bind & TEX_RTV) ||
        (d && ((d->format && d->format != t->desc.format) || d->dimension != 4 || d->mip)))
        return TEX_INVALID;
    return make_texture_view(t, tex_view_methods, out);
}
Hr d3d_srv(Object *device, D3DTexture *t, const ShaderViewDesc *d, void **out) {
    if (out) *out = NULL;
    if (!tex_owned(t, device) || !(t->desc.bind & TEX_SRV) ||
        (d && ((d->format && d->format != t->desc.format) || d->dimension != 4 ||
               d->mip || (d->levels != 1 && d->levels != UINT32_MAX)))) return TEX_INVALID;
    return make_texture_view(t, tex_srv_methods, out);
}
