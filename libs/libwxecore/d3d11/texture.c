// SPDX-License-Identifier: MIT
// ID3D11Texture2D and its IDXGISurface.
#include "texture.h"
#include "device10.h"

static const Guid tex_resource_id = {0xdc8e63f3,0xd12b,0x4952,{0xb4,0x7b,0x5e,0x45,0x02,0x6a,0x86,0x2d}};
const Guid tex_id = {0x6f15aaf2,0xd208,0x4e89,{0x9a,0xb4,0x48,0x95,0x35,0xd3,0x4f,0x9c}};

static void tex_device_ref(Object *device, unsigned slot) {
    ((unsigned (*)(Object *))device->methods[slot])(device);
}
D3DTexture *tex_owner(Surface *s) {
    return (D3DTexture *)((char *)s - offsetof(D3DTexture, dxgi));
}
Hr tex_query(D3DTexture *t, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (guid_equal(iid, &iid_unknown) || (is_ten(t->device)
        ? ten_iid(iid, 0) || ten_iid(iid, 1) || ten_iid(iid, 4)
        : guid_equal(iid, &d3d_child_id) || guid_equal(iid, &tex_resource_id) || guid_equal(iid, &tex_id)))
        *out = t;
    else if (guid_equal(iid, &iid_dxgi_object) || guid_equal(iid, &iid_subobject) || guid_equal(iid, &iid_surface))
        *out = &t->dxgi;
    else return NO_INTERFACE;
    com_retain(&t->base);
    return 0;
}
unsigned tex_release(D3DTexture *t) {
    unsigned refs = __atomic_sub_fetch(&t->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        com_release(&t->storage->base);
        tex_device_ref(t->device, 2);
        HeapFree(GetProcessHeap(), 0, t);
    }
    return refs;
}
void tex_device(D3DTexture *t, Object **out) {
    if (out) {
        tex_device_ref(t->device, 1);
        *out = t->device;
    }
}
void tex_type(D3DTexture *t, unsigned *out) {
    (void)t;
    if (out) *out = 3; // D3D11_RESOURCE_DIMENSION_TEXTURE2D
}
void tex_set_priority(D3DTexture *t, unsigned p) {
    __atomic_store_n(&t->priority, p, __ATOMIC_RELAXED);
}
unsigned tex_priority(D3DTexture *t) {
    return __atomic_load_n(&t->priority, __ATOMIC_RELAXED);
}
void tex_desc(D3DTexture *t, D3DTextureDesc *out) {
    if (out) *out = t->desc;
}
static Hr tex_dxgi_query(Surface *s, const Guid *iid, void **out) {
    return tex_query(tex_owner(s), iid, out);
}
static unsigned tex_dxgi_retain(Surface *s) { return com_retain(&tex_owner(s)->base); }
static unsigned tex_dxgi_release(Surface *s) { return tex_release(tex_owner(s)); }
static Hr tex_dxgi_device(Surface *s, const Guid *iid, void **out) {
    Object *d = tex_owner(s)->device;
    return ((Hr (*)(Object *, const Guid *, void **))d->methods[0])(d, iid, out);
}
static Hr tex_dxgi_desc(Surface *s, SurfaceDesc *out) {
    return cpu_surface_desc(tex_owner(s)->storage, out);
}

// Distinguish the caller that owns a mapping. Unmap via another API must
// never release a live D2D drawing session or an in-flight copy.
int tex_acquire(CpuSurface *s, unsigned owner) {
    unsigned idle = 0;
    return __atomic_compare_exchange_n(&s->mapped, &idle, owner, 0,
                                       __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}
Hr tex_finish(CpuSurface *s, unsigned owner) {
    return __atomic_compare_exchange_n(&s->mapped, &owner, 0, 0,
                                       __ATOMIC_RELEASE, __ATOMIC_RELAXED) ? 0 : INVALID_CALL;
}
int tex_access(D3DTexture *t, unsigned mode) {
    if (t->desc.usage == TEX_DYNAMIC) return mode == 4; // WRITE_DISCARD
    if (t->desc.usage != TEX_STAGING || !mode || mode > 3) return 0;
    return (!(mode & MAP_READ) || (t->desc.cpu & TEX_READ)) &&
           (!(mode & MAP_WRITE) || (t->desc.cpu & TEX_WRITE));
}
static Hr tex_dxgi_map(Surface *s, MappedRect *out, unsigned flags) {
    D3DTexture *t = tex_owner(s);
    unsigned mode = flags == (MAP_WRITE | MAP_DISCARD) ? 4 : flags;
    if (!out || flags == MAP_DISCARD || !tex_access(t, mode) ||
        !tex_acquire(t->storage, TEX_DXGI_MAP)) return INVALID_CALL;
    *out = (MappedRect){(int)t->storage->pitch, t->storage->pixels};
    return 0;
}
static Hr tex_dxgi_unmap(Surface *s) {
    return tex_finish(tex_owner(s)->storage, TEX_DXGI_MAP);
}

// A D2D drawing session on a texture of this library.
Hr tex_d2d_map(Surface *s, MappedRect *out) {
    CpuSurface *store = tex_owner(s)->storage;
    if (!out) return tex_finish(store, TEX_D2D_MAP);
    if (!tex_acquire(store, TEX_D2D_MAP)) return INVALID_CALL;
    *out = (MappedRect){(int)store->pitch, store->pixels};
    return 0;
}
const void *const tex_methods[] = {
    tex_query, com_retain, tex_release, tex_device, com_get_data, com_set_data, com_set_interface,
    tex_type, tex_set_priority, tex_priority, tex_desc
};
const void *const tex_dxgi_methods[] = {
    tex_dxgi_query, tex_dxgi_retain, tex_dxgi_release, com_set_data, com_set_interface,
    com_get_data, com_no_parent, tex_dxgi_device, tex_dxgi_desc, tex_dxgi_map, tex_dxgi_unmap
};

void tex_upload(CpuSurface *dst, const unsigned char *data, unsigned pitch) {
    for (unsigned y = 0; y < dst->desc.height; ++y)
        __builtin_memcpy(dst->pixels + y * dst->pitch, data + (size_t)y * pitch, dst->desc.width * 4);
}

Hr d3d_texture(Object *device, const D3DTextureDesc *d, const D3DInitial *initial, void **out) {
    if (out) *out = NULL;
    unsigned edge = d3d_max_edge(device);
    if (!d || !d->width || !d->height || d->width > edge || d->height > edge ||
        !d->slices || !d->samples || d->usage > TEX_STAGING ||
        (initial && (!initial->data || initial->pitch < d->width * 4))) return TEX_INVALID;
    if (!dx_color_format(d->format) || d->samples != 1 || d->quality || d->slices != 1 ||
        (d->mips != 1 && (d->mips || d->width > 1 || d->height > 1)) ||
        d->misc || (d->bind & ~(TEX_RTV | TEX_SRV))) return UNSUPPORTED;
    if ((d->cpu & ~(TEX_WRITE | TEX_READ)) || ((d->bind & TEX_RTV) && d->usage != TEX_DEFAULT) ||
        (d->bind && d->usage == TEX_STAGING) ||
        (d->usage <= TEX_IMMUTABLE && d->cpu) ||
        (d->usage == TEX_IMMUTABLE && !initial) ||
        (d->usage == TEX_DYNAMIC && d->cpu != TEX_WRITE) ||
        (d->usage == TEX_STAGING && !d->cpu)) return TEX_INVALID;
    if (!out) return 1; // S_FALSE, descriptor validation without allocation
    SurfaceDesc desc = {d->width, d->height, d->format, 1, 0};
    void *store;
    Hr hr = WxeCreateSoftwareSurface(&desc, &store);
    if (hr) return hr;
    D3DTexture *t = HeapAlloc(GetProcessHeap(), 8, sizeof(*t));
    if (!t) {
        com_release(store);
        return NO_MEMORY;
    }
    t->base = (Object){is_ten(device) ? tex10_methods : tex_methods, 1};
    t->device = device;
    tex_device_ref(device, 1);
    t->dxgi.methods = tex_dxgi_methods;
    t->storage = store;
    t->desc = *d;
    t->desc.mips = 1;
    t->priority = 0x78000000; // DXGI_RESOURCE_PRIORITY_NORMAL
    if (initial) tex_upload(t->storage, initial->data, initial->pitch);
    *out = t;
    return 0;
}

int tex_owned(const D3DTexture *t, Object *device) {
    return t && (t->base.methods == tex_methods || t->base.methods == tex10_methods) && t->device == device;
}
