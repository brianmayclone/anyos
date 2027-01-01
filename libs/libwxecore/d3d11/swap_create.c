// SPDX-License-Identifier: MIT
#include "swap_create.h"
#include "adapter.h"
#include "device.h"
#include "dxgi_device.h"
#include "provider.h"
#include "queue_buffers.h"
#include "swap_buffers.h"
#include "swap_fullscreen.h"
#include "window_pixels.h"

__declspec(dllimport) uintptr_t CreateSemaphoreW(void *, int, int, const uint16_t *);
__declspec(dllimport) int CloseHandle(uintptr_t);

// DXGI_USAGE_BACK_BUFFER: programs may say it, a chain has it anyway.
#define USAGE_BACK_BUFFER 0x40u

// DEVICE is one of this library, REAL is one of another or QUEUE is a
// Direct3D 12 command queue.
static Hr swap_create(Object *f, Object *device, Object *real, Object *queue, const SwapDesc *d, unsigned stretch,
                      unsigned alpha, void **out) {
    uintptr_t dc = d->window ? WxeGetSurface(d->window) : 0;
    if (d->window && !dc) return INVALID_CALL;
    const int full = d->window && !d->windowed;
    Swap *s = HeapAlloc(GetProcessHeap(),8,sizeof(*s));
    if (!s) return NO_MEMORY;
    s->base = (Object){swap_methods,1};
    s->desc = *d;
    s->desc.windowed = 1;
    s->dc = dc;
    s->stretch = stretch;
    s->alpha = alpha;
    void *own = NULL;
    Hr hr = 0;
    if (real || queue) {
        hr = wxe_builtin_device(&own);
        if (!hr) {
            device = own;
            ((D3DDevice *)own)->edge = 8192;
        }
        if (!hr && queue) {
            REAL(queue,COM_RETAIN)(queue);
            s->queue = queue;
        } else if (!hr) {
            REAL(real,COM_RETAIN)(real);
            s->real = real;
            s->context = real_context(real);
        }
    }
    s->device = device;
    if (!hr && (d->flags & SWAP_WAITABLE)) {
        s->latency = 1;
        s->waitable = CreateSemaphoreW(NULL,1,SWAP_LATENCY,NULL);
        if (!s->waitable) hr = NO_MEMORY;
    }
    if (!hr) hr = swap_allocate(s,d->buffers,d->width,d->height,d->format);
    if (own) com_release(own); // the texture keeps it
    if (hr) {
        real_release(s->context);
        real_release(s->real);
        real_release(s->queue);
        if (s->waitable) CloseHandle(s->waitable);
        HeapFree(GetProcessHeap(),0,s);
        return hr;
    }
    com_retain(f);
    s->factory = f;
    *out = s;
    if (full) swap_set_fullscreen(s,1,NULL); // otherwise it stays a window
    return 0;
}
static Hr swap_create1(Object *f, void *raw, uintptr_t window, const SwapDesc1 *d,
                       const FullscreenDesc *full, void *output, void **out);
Hr factory_swapchain(Object *f, void *raw, void *desc, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    Object *device = raw;
    // A factory accepts IDXGIDevice as well as the D3D interface. Retain
    // the canonical device through the swap texture, never the tear-off.
    if (device && device->methods == dx_device_methods)
        device = &dx_owner(device)->base;
    SwapDesc *d = desc;
    if (!device || !d || !d->window) return INVALID_CALL;
    Object *real = NULL;
    if (d->effect == 3 || d->effect == 4 ||
        (device->methods != d3d_device_methods && !is_ten(device) && !(real = real_device(device)))) {
        // The flip models are the same through either entry point, and
        // Direct3D 12 knows no other.
        SwapDesc1 one = {d->width,d->height,d->format,0,d->samples,d->quality,d->usage,d->buffers,0,d->effect,0,d->flags};
        FullscreenDesc full = {d->numerator,d->denominator,d->scan,d->scaling,d->windowed};
        return swap_create1(f,device,d->window,&one,&full,NULL,out);
    }
    // The single buffer is preserved across Present. This also supplies
    // the sequential model's content guarantee without a buffer rotation. More
    // buffers only make a queue for the screen, which is not needed here.
    if (!dx_color_format(d->format) || d->effect > 1 || (d->flags & ~2u) || d->samples != 1 ||
        d->quality || !d->buffers || d->buffers > SWAP_BUFFERS || (d->usage & ~(0x10u | USAGE_BACK_BUFFER)) != 0x20) {
        real_release(real);
        return UNSUPPORTED;
    }
    Hr hr = swap_create(f,device,real,NULL,d,0,0,out);
    real_release(real);
    return hr;
}
// The DXGI 1.2 entry points. The bit block transfer models keep their single
// preserved buffer, the flip models rotate between two and sixteen.
static Hr swap_create1(Object *f, void *raw, uintptr_t window, const SwapDesc1 *d,
                       const FullscreenDesc *full, void *output, void **out) {
    (void)output; // There is one monitor, so a chain is on no other.
    if (!out) return INVALID_CALL;
    *out = NULL;
    Object *device = raw;
    if (device && device->methods == dx_device_methods)
        device = &dx_owner(device)->base;
    if (!device || !d) return INVALID_CALL;
    int flips = d->effect == 3 || d->effect == 4;
    if (d->effect > 4 || d->effect == 2 || d->alpha > ALPHA_IGNORE || d->scaling > 2 ||
        (flips && (d->buffers < 2 || d->buffers > SWAP_BUFFERS || d->samples != 1)) ||
        (!flips && d->scaling)) return INVALID_CALL;
    // Composition chains stretch, flip and never carry straight alpha. A
    // window chain has no use for its alpha channel.
    if (window ? d->alpha == ALPHA_PREMULTIPLIED || d->alpha == ALPHA_STRAIGHT
               : !flips || d->scaling || d->alpha == ALPHA_STRAIGHT) return INVALID_CALL;
    if (d->stereo || d->quality || d->samples != 1 ||
        !dx_color_format(d->format) || d->format != dx_linear_format(d->format) ||
        (d->flags & ~(flips ? 2u | SWAP_WAITABLE : 2u)) || (d->usage & ~(0x30u | USAGE_BACK_BUFFER)) || (!flips && (!d->buffers || d->buffers > SWAP_BUFFERS))) return UNSUPPORTED;
    SwapDesc old = {d->width,d->height,0,0,d->format,0,0,1,0,d->usage,d->buffers,window,1,d->effect,d->flags};
    if (full) {
        old.numerator = full->numerator;
        old.denominator = full->denominator;
        old.scan = full->scan;
        old.scaling = full->scaling;
        old.windowed = full->windowed;
    }
    Object *real = NULL, *queue = NULL;
    if (device->methods != d3d_device_methods && !is_ten(device) && !(real = real_device(device)) &&
        !(queue = queue_of(device))) return INVALID_CALL;
    // Direct3D 12 knows only the flip models.
    Hr hr = queue && !flips ? INVALID_CALL : swap_create(f,device,real,queue,&old,d->scaling,d->alpha,out);
    real_release(real);
    real_release(queue);
    return hr;
}
Hr swap_for_window(Object *f, void *device, uintptr_t window, const SwapDesc1 *d,
                          const FullscreenDesc *full, void *output, void **out) {
    if (out) *out = NULL;
    return window ? swap_create1(f,device,window,d,full,output,out) : INVALID_CALL;
}
Hr swap_for_composition(Object *f, void *device, const SwapDesc1 *d, void *output, void **out) {
    return swap_create1(f,device,0,d,NULL,output,out);
}

__declspec(dllexport) Hr D3D11CreateDeviceAndSwapChain(void *adapter, unsigned driver,
    uintptr_t module, unsigned flags, const unsigned *levels, unsigned count, unsigned sdk,
    SwapDesc *desc, void **swap, void **device, unsigned *selected, void **context) {
    if (swap) *swap = NULL;
    if (device) *device = NULL;
    if (context) *context = NULL;
    if (selected) *selected = 0;
    if (!swap && !desc)
        return D3D11CreateDevice(adapter,driver,module,flags,levels,count,sdk,device,selected,context);
    if (!swap || !desc) return 0x80070057;
    void *dev = NULL, *ctx = NULL;
    unsigned level = 0;
    Hr hr = D3D11CreateDevice(adapter,driver,module,flags,levels,count,sdk,&dev,&level,
                              context ? &ctx : NULL);
    if (hr) return hr;
    int own = ((Object *)dev)->methods == d3d_device_methods;
    DxBackend *backend = own ? (DxBackend *)((D3DDevice *)dev)->adapter : adapter ? adapter : &dx_backends[0];
    hr = factory_swapchain(dx_factory_of(backend),dev,desc,swap);
    if (!hr && selected) *selected = level;
    if (!hr && context) *context = ctx;
    else real_release(ctx);
    if (!hr && device) *device = dev;
    else real_release(dev);
    return hr;
}
