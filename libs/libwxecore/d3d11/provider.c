// SPDX-License-Identifier: MIT
// Loads the provider and moves pixels between its textures and memory.
#include "provider.h"

__declspec(dllimport) uintptr_t LoadLibraryW(const uint16_t *);
__declspec(dllimport) void *GetProcAddress(uintptr_t, const char *);
__declspec(dllimport) unsigned GetEnvironmentVariableW(const uint16_t *, uint16_t *, unsigned);

void real_release(void *object) {
    if (object) REAL(object, COM_RELEASE)(object);
}
// Whether somebody else holds a reference as well.
int real_held(void *object) {
    if (!object) return 0;
    REAL(object, COM_RETAIN)(object);
    return REAL(object, COM_RELEASE)(object) != 1;
}
CreateDevice *real_provider(void) {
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
// A Direct3D 11 device that draws on a queue of Direct3D 12. Only the provider
// can make one, and only on a device of the Direct3D 12 provider.
__declspec(dllexport) Hr D3D11On12CreateDevice(void *device12, unsigned flags, const unsigned *levels, unsigned count,
                                               void *const *queues, unsigned queue_count, unsigned node, void **device,
                                               void **context, unsigned *level) {
    typedef Hr Create(void *, unsigned, const unsigned *, unsigned, void *const *, unsigned, unsigned, void **, void **,
                      unsigned *);
    if (device) *device = NULL;
    if (context) *context = NULL;
    if (level) *level = 0;
    uintptr_t module = real_provider() ? LoadLibraryW(u"C:\\Windows\\System32\\wxe-d3d11.dll") : 0;
    Create *create = module ? (Create *)GetProcAddress(module, "D3D11On12CreateDevice") : NULL;
    if (!create) return UNSUPPORTED;
    return create(device12, flags, levels, count, queues, queue_count, node, device, context, level);
}
// The list is in order of preference, and a device has the first level that is
// supported. Only a program that asks for 9_1 before all others gets the small
// built-in device, which needs neither shaders nor a second copy of each frame.
int real_wanted(const unsigned *levels, unsigned count) {
    return !levels || !count || levels[0] != 0x9100;
}
// The ID3D11Device behind an interface of a device of another library.
Object *real_device(void *object) {
    void *device = NULL;
    if (!object || REAL(object, COM_QUERY, const Guid *, void **)(object, &d3d_device_id, &device)) return NULL;
    return device;
}
Hr real_texture(Object *device, unsigned w, unsigned h, unsigned format, unsigned usage,
                       unsigned bind, unsigned cpu, Object **out) {
    D3DTextureDesc desc = {w, h, 1, 1, format, 1, 0, usage, bind, cpu, 0};
    return REAL(device, DEV_TEXTURE, const D3DTextureDesc *, const void *, Object **)(device, &desc, NULL, out);
}
Object *real_context(Object *device) {
    Object *context = NULL;
    REAL(device, DEV_CONTEXT, Object **)(device, &context);
    return context;
}
void real_copy(Object *context, Object *to, Object *from) {
    REAL(context, CTX_COPY, void *, void *)(context, to, from);
}
Hr real_map(Object *context, Object *staging, unsigned mode, D3DMapped *out) {
    return REAL(context, CTX_MAP, void *, unsigned, unsigned, unsigned, D3DMapped *)(context, staging, 0, mode, 0, out);
}
void real_unmap(Object *context, Object *staging) {
    REAL(context, CTX_UNMAP, void *, unsigned)(context, staging, 0);
}

// Read RECTS of a texture through its staging copy into the same place of a
// software surface. Without rectangles the whole texture is read.
Hr real_fetch(Object *context, Object *texture, Object *staging, CpuSurface *to,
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
