// SPDX-License-Identifier: MIT
// Direct2D draws on the processor. For a texture of a provider it works on
// a mapped copy, which returns to the texture when the drawing ends.
#include "d2d_access.h"
#include "provider.h"

typedef struct RealMap {
    struct RealMap *next;
    Surface *surface;
    Object *texture, *context, *staging;
    int write;
} RealMap;
static RealMap *real_maps;
static unsigned real_maps_lock;
static void real_maps_enter(void) {
    while (__atomic_exchange_n(&real_maps_lock, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
}
static void real_maps_leave(void) { __atomic_store_n(&real_maps_lock, 0, __ATOMIC_RELEASE); }
static Object *real_surface_texture(Surface *s, D3DTextureDesc *desc) {
    void *texture = NULL;
    if (REAL(s, COM_QUERY, const Guid *, void **)(s, &tex_id, &texture) || !texture) return NULL;
    REAL(texture, TEX_DESC, D3DTextureDesc *)(texture, desc);
    return texture;
}
static void real_map_free(RealMap *m) {
    real_release(m->staging);
    real_release(m->context);
    real_release(m->texture);
    HeapFree(GetProcessHeap(), 0, m);
}
static Hr real_surface_map(Surface *s, MappedRect *out, int write) {
    RealMap *m = HeapAlloc(GetProcessHeap(), 8, sizeof(*m));
    if (!m) return NO_MEMORY;
    D3DTextureDesc desc;
    Object *device = NULL;
    D3DMapped map = {0};
    m->surface = s;
    m->write = write;
    m->texture = real_surface_texture(s, &desc);
    Hr hr = m->texture ? 0 : INVALID_CALL;
    if (!hr) {
        REAL(m->texture, CHILD_DEVICE, Object **)(m->texture, &device);
        m->context = real_context(device);
        hr = real_texture(device, desc.width, desc.height, desc.format, TEX_STAGING, 0,
                          TEX_READ | TEX_WRITE, &m->staging);
        real_release(device);
    }
    if (!hr) {
        real_copy(m->context, m->staging, m->texture);
        hr = real_map(m->context, m->staging, MAP_READ | MAP_WRITE, &map);
    }
    if (!hr) {
        real_maps_enter();
        for (RealMap *o = real_maps; o; o = o->next)
            if (o->surface == s) hr = INVALID_CALL;
        if (!hr) {
            m->next = real_maps;
            real_maps = m;
        }
        real_maps_leave();
        if (hr) real_unmap(m->context, m->staging);
    }
    if (hr) {
        real_map_free(m);
        return hr;
    }
    *out = (MappedRect){(int)map.pitch, map.data};
    return 0;
}
static Hr real_surface_unmap(Surface *s) {
    real_maps_enter();
    RealMap **p = &real_maps;
    while (*p && (*p)->surface != s) p = &(*p)->next;
    RealMap *m = *p;
    if (m) *p = m->next;
    real_maps_leave();
    if (!m) return INVALID_CALL;
    real_unmap(m->context, m->staging);
    if (m->write) real_copy(m->context, m->texture, m->staging);
    real_map_free(m);
    return 0;
}

int wxe_d3d_backend(Surface *s, unsigned options) {
    D3DTextureDesc desc;
    if (s->methods == tex_dxgi_methods) desc = tex_owner(s)->desc;
    else {
        Object *texture = real_surface_texture(s, &desc);
        if (!texture) return 0;
        real_release(texture);
        if (desc.usage != TEX_DEFAULT || desc.mips != 1 || desc.slices != 1) return -1;
    }
    if ((options & 1) && !(desc.bind & TEX_RTV)) return -1;
    if (!(options & 2) && !(desc.bind & TEX_SRV)) return -1;
    return s->methods == tex_dxgi_methods && d3d_uses_gpu(tex_owner(s)->device) ? 2 : 1;
}
Hr wxe_d3d_draw(Surface *s, MappedRect *out) {
    if (s->methods != tex_dxgi_methods) return out ? real_surface_map(s, out, 1) : real_surface_unmap(s);
    return tex_d2d_map(s, out);
}
Hr wxe_d3d_read(Surface *s, MappedRect *out) {
    return s->methods != tex_dxgi_methods ? real_surface_map(s, out, 0) : tex_d2d_map(s, out);
}
Hr wxe_d3d_bitmap_write(Surface *s, MappedRect *out) {
    if (s->methods == tex_dxgi_methods && tex_owner(s)->desc.usage != TEX_DEFAULT) return INVALID_CALL;
    return wxe_d3d_draw(s, out);
}
