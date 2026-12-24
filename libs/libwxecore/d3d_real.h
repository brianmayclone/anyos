// SPDX-License-Identifier: MIT
// Direct3D 11 devices that execute shaders. The image can carry DXVK as
// wxe-d3d11.dll on top of the Vulkan driver wxe-vulkan.dll. DXVK only makes
// the device and draws. Adapters, swap chains, DirectComposition and Direct2D
// stay in this library and reach its textures through public COM methods.
// Included in dxgi.c before d3d_swap.h.
#pragma once
__declspec(dllimport) uintptr_t LoadLibraryW(const uint16_t *);
__declspec(dllimport) void *GetProcAddress(uintptr_t, const char *);
__declspec(dllimport) unsigned GetEnvironmentVariableW(const uint16_t *, uint16_t *, unsigned);
typedef Hr CreateDevice(void *, unsigned, uintptr_t, unsigned, const unsigned *, unsigned, unsigned,
                        void **, unsigned *, void **);

// Method SLOT of a COM object from any library.
#define REAL(object, slot, ...) \
    ((Hr (*)(void *, ##__VA_ARGS__))((Object *)(object))->methods[slot])
enum { COM_QUERY = 0, COM_RETAIN = 1, COM_RELEASE = 2, DEV_TEXTURE = 5, DEV_REMOVED = 39, DEV_CONTEXT = 40,
       CHILD_DEVICE = 3, TEX_DESC = 10, CTX_MAP = 14, CTX_UNMAP = 15, CTX_REGION = 46, CTX_COPY = 47 };

static void real_release(void *object) {
    if (object) REAL(object, COM_RELEASE)(object);
}
// Whether somebody else holds a reference as well.
static int real_held(void *object) {
    if (!object) return 0;
    REAL(object, COM_RETAIN)(object);
    return REAL(object, COM_RELEASE)(object) != 1;
}
static CreateDevice *real_provider(void) {
    static CreateDevice *entry;
    static unsigned missing;
    CreateDevice *found = __atomic_load_n(&entry, __ATOMIC_ACQUIRE);
    if (found || __atomic_load_n(&missing, __ATOMIC_RELAXED)) return found;
    uint16_t value[8];
    static const uint16_t builtin[] = u"builtin";
    unsigned n = GetEnvironmentVariableW(u"WXE_D3D11_PROVIDER", value, 8);
    if (n != 7 || __builtin_memcmp(value, builtin, sizeof(builtin))) {
        uintptr_t module = LoadLibraryW(u"C:\\Windows\\System32\\wxe-d3d11.dll");
        if (module) found = (CreateDevice *)GetProcAddress(module, "D3D11CreateDevice");
    }
    if (found) __atomic_store_n(&entry, found, __ATOMIC_RELEASE);
    else __atomic_store_n(&missing, 1, __ATOMIC_RELAXED);
    return found;
}
// Programs that are content with level 9_1 keep the small built-in device. It
// starts at once and needs neither shaders nor a second copy of each frame.
static int real_wanted(const unsigned *levels, unsigned count) {
    for (unsigned i = 0; levels && i < count; ++i)
        if (levels[i] == 0x9100) return 0;
    return 1;
}
// The ID3D11Device behind an interface of a device of another library.
static Object *real_device(void *object) {
    void *device = NULL;
    if (!object || REAL(object, COM_QUERY, const Guid *, void **)(object, &d3d_device_id, &device)) return NULL;
    return device;
}
static Hr real_texture(Object *device, unsigned w, unsigned h, unsigned format, unsigned usage,
                       unsigned bind, unsigned cpu, Object **out) {
    D3DTextureDesc desc = {w, h, 1, 1, format, 1, 0, usage, bind, cpu, 0};
    return REAL(device, DEV_TEXTURE, const D3DTextureDesc *, const void *, Object **)(device, &desc, NULL, out);
}
static Object *real_context(Object *device) {
    Object *context = NULL;
    REAL(device, DEV_CONTEXT, Object **)(device, &context);
    return context;
}
static void real_copy(Object *context, Object *to, Object *from) {
    REAL(context, CTX_COPY, void *, void *)(context, to, from);
}
static Hr real_map(Object *context, Object *staging, unsigned mode, D3DMapped *out) {
    return REAL(context, CTX_MAP, void *, unsigned, unsigned, unsigned, D3DMapped *)(context, staging, 0, mode, 0, out);
}
static void real_unmap(Object *context, Object *staging) {
    REAL(context, CTX_UNMAP, void *, unsigned)(context, staging, 0);
}

// Read RECTS of a texture through its staging copy into the same place of a
// software surface. Without rectangles the whole texture is read.
static Hr real_fetch(Object *context, Object *texture, Object *staging, CpuSurface *to,
                     const int *rects, unsigned count) {
    const int all[4] = {0, 0, (int)to->desc.width, (int)to->desc.height};
    if (!count) {
        rects = all;
        count = 1;
    }
    for (unsigned i = 0; i < count; ++i) {
        const int *r = rects + i * 4;
        if (r[0] >= r[2] || r[1] >= r[3]) continue;
        TextureBox box = {r[0], r[1], 0, r[2], r[3], 1};
        REAL(context, CTX_REGION, void *, unsigned, unsigned, unsigned, unsigned, void *, unsigned, const TextureBox *)
            (context, staging, 0, r[0], r[1], 0, texture, 0, &box);
    }
    D3DMapped map;
    Hr hr = real_map(context, staging, MAP_READ, &map);
    if (hr) return hr;
    for (unsigned i = 0; i < count; ++i) {
        const int *r = rects + i * 4;
        for (int y = r[1]; r[0] < r[2] && y < r[3]; ++y)
            __builtin_memcpy(to->pixels + (size_t)y * to->pitch + r[0] * 4,
                             (unsigned char *)map.data + (size_t)y * map.pitch + r[0] * 4, (size_t)(r[2] - r[0]) * 4);
    }
    real_unmap(context, staging);
    return 0;
}

// Direct2D draws on the processor. For a texture of such a device it works on
// a mapped copy, which returns to the texture when the drawing ends.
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

// Private D2D access to render targets. Do not expose CPU map permission on
// DEFAULT resources to callers of IDXGISurface::Map.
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
