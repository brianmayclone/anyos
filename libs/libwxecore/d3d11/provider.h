// SPDX-License-Identifier: MIT
// Direct3D 11 devices that execute shaders. The image can carry DXVK as
// wxe-d3d11.dll on top of the Vulkan driver wxe-vulkan.dll. DXVK only makes
// the device and draws. Adapters, swap chains, DirectComposition and Direct2D
// stay in this library and reach its textures through public COM methods.
#pragma once
#include "texture.h"

typedef Hr CreateDevice(void *, unsigned, uintptr_t, unsigned, const unsigned *, unsigned, unsigned,
                        void **, unsigned *, void **);

// Method SLOT of a COM object from any library.
#define REAL(object, slot, ...) \
    ((Hr (*)(void *, ##__VA_ARGS__))((Object *)(object))->methods[slot])
enum { COM_QUERY = 0, COM_RETAIN = 1, COM_RELEASE = 2, DEV_TEXTURE = 5, DEV_REMOVED = 39, DEV_CONTEXT = 40,
       CHILD_DEVICE = 3, TEX_DESC = 10, CTX_MAP = 14, CTX_UNMAP = 15, CTX_REGION = 46, CTX_COPY = 47 };

void real_release(void *object);
int real_held(void *object);
CreateDevice *real_provider(void);
int real_wanted(const unsigned *levels, unsigned count);
Object *real_device(void *object);
Hr real_texture(Object *device, unsigned w, unsigned h, unsigned format, unsigned usage,
                       unsigned bind, unsigned cpu, Object **out);
Object *real_context(Object *device);
void real_copy(Object *context, Object *to, Object *from);
Hr real_map(Object *context, Object *staging, unsigned mode, D3DMapped *out);
void real_unmap(Object *context, Object *staging);
Hr real_fetch(Object *context, Object *texture, Object *staging, CpuSurface *to,
                     const int *rects, unsigned count);
