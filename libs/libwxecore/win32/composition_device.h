// SPDX-License-Identifier: MIT
// A compositor retains the actual Direct2D render domain. Calls are confined
// to the compositor thread, including replacement after a device loss.
#pragma once
typedef struct { Object base; void *renderer; } GraphicsDevice;
typedef u32 (*RendererRef)(void *);
typedef u32 (*RendererQuery)(void *, const Guid *, void **);

static void drop_renderer(GraphicsDevice *device) {
    if (device->renderer) (*(RendererRef **)device->renderer)[2](device->renderer);
}
static u32 renderer_interface(void *source, void **out) {
    static const Guid device = {0x47dd575d, 0xac05, 0x4cdd,
        {0x80, 0x49, 0x9b, 0x02, 0xcd, 0x16, 0xf4, 0x4c}};
    *out = NULL;
    if (!source) return BAD_ARG;
    u32 hr = (*(RendererQuery **)source)[0](source, &device, out);
    return hr || *out ? hr : NO_INTERFACE;
}
static u32 graphics_create(Object *link, void *source, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (((Compositor *)link->snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    GraphicsDevice *device = malloc(sizeof *device);
    if (!device) return NOMEM;
    u32 hr = renderer_interface(source, &device->renderer);
    if (hr) { free(device); return hr; }
    device->base = (Object){methods(GRAPHICS_DEVICE), 1, GRAPHICS_DEVICE, link->snapshot, NULL};
    retain(link->snapshot);
    *out = device;
    return 0;
}
static u32 graphics_get(Object *link, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    GraphicsDevice *device = (GraphicsDevice *)link->snapshot;
    if (((Compositor *)device->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    *out = device->renderer;
    (*(RendererRef **)*out)[1](*out);
    return 0;
}
static u32 graphics_set(Object *link, void *source) {
    GraphicsDevice *device = (GraphicsDevice *)link->snapshot;
    if (((Compositor *)device->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    void *next;
    u32 hr = renderer_interface(source, &next);
    if (hr) return hr;
    void *previous = device->renderer;
    device->renderer = next;
    (*(RendererRef **)previous)[2](previous);
    return 0;
}
static u32 graphics_no_surface(Object *o, Size2 size, u32 format, u32 alpha, void **out) {
    (void)o; (void)size; (void)format; (void)alpha;
    if (!out) return POINTER;
    *out = NULL;
    return NOT_IMPL;
}
