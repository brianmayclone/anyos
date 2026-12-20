// SPDX-License-Identifier: MIT
// A compositor retains the actual Direct2D render domain. Calls are confined
// to the compositor thread, including replacement after a device loss.
#pragma once
typedef struct DeviceObserver {
    struct DeviceObserver *next;
    void *handler;
    int64_t token;
} DeviceObserver;
typedef struct { Object base; void *renderer; DeviceObserver *observers; } GraphicsDevice;
typedef u32 (*RendererRef)(void *);
typedef u32 (*RendererQuery)(void *, const Guid *, void **);

static void drop_renderer(GraphicsDevice *device) {
    while (device->observers) {
        DeviceObserver *item = device->observers;
        device->observers = item->next;
        (*(RendererRef **)item->handler)[2](item->handler);
        free(item);
    }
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
    device->observers = NULL;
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
static u32 graphics_subscribe(GraphicsDevice *device, void *handler, int64_t *token) {
    static int64_t next_token;
    if (!token) return POINTER;
    *token = 0;
    if (!handler) return BAD_ARG;
    if (((Compositor *)device->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    DeviceObserver *item = malloc(sizeof *item);
    if (!item) return NOMEM;
    (*(RendererRef **)handler)[1](handler);
    *token = __atomic_add_fetch(&next_token, 1, __ATOMIC_RELAXED);
    *item = (DeviceObserver){NULL,handler,*token};
    DeviceObserver **end = &device->observers;
    while (*end) end = &(*end)->next;
    *end = item;
    return 0;
}
static u32 graphics_unsubscribe(GraphicsDevice *device, int64_t token) {
    if (((Compositor *)device->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    for (DeviceObserver **pos = &device->observers; *pos; pos = &(*pos)->next) {
        DeviceObserver *item = *pos;
        if (item->token != token) continue;
        *pos = item->next;
        (*(RendererRef **)item->handler)[2](item->handler);
        free(item);
        break;
    }
    return 0;
}
static u32 graphics_set(Object *link, void *source) {
    GraphicsDevice *device = (GraphicsDevice *)link->snapshot;
    if (((Compositor *)device->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    void *next;
    u32 hr = renderer_interface(source, &next);
    if (hr) return hr;
    // A delegate may remove itself or other handlers during Invoke.
    size_t count = 0;
    for (DeviceObserver *p = device->observers; p; p = p->next) ++count;
    void **handlers = NULL;
    void *args = NULL;
    if (count) {
        handlers = malloc(count * sizeof *handlers);
        hr = handlers ? make(DEVICE_REPLACED, device->base.snapshot, NULL, &args) : NOMEM;
        if (hr) {
            free(handlers);
            (*(RendererRef **)next)[2](next);
            return hr;
        }
        size_t i = 0;
        for (DeviceObserver *p = device->observers; p; p = p->next) {
            handlers[i++] = p->handler;
            (*(RendererRef **)p->handler)[1](p->handler);
        }
    }
    retain(&device->base);
    void *previous = device->renderer;
    device->renderer = next;
    (*(RendererRef **)previous)[2](previous);
    typedef u32 (*Invoke)(void *, GraphicsDevice *, void *);
    for (size_t i = 0; i < count; ++i) {
        void *handler = handlers[i];
        (*(Invoke **)handler)[3](handler, device, args);
        (*(RendererRef **)handler)[2](handler);
    }
    if (args) release(args);
    free(handlers);
    release(&device->base);
    return 0;
}
static u32 graphics_no_surface(Object *o, Size2 size, u32 format, u32 alpha, void **out) {
    (void)o; (void)size; (void)format; (void)alpha;
    if (!out) return POINTER;
    *out = NULL;
    return NOT_IMPL;
}
