// SPDX-License-Identifier: MIT
// Windowed DXGI discard and sequential presentation. The texture and window DC
// use independent strides. Presentation always targets the owning HWND.
#pragma once
__declspec(dllimport) uintptr_t WxeGetSurface(uintptr_t);
uint32_t *wxe_dc_pixels(uintptr_t, int *, int *, int *);
void *wxe_begin_present(uintptr_t);
void wxe_end_present(void *);
void wxe_dc_dirty(uintptr_t);
int wxe_dc_present(uintptr_t);

typedef struct {
    unsigned width, height, numerator, denominator, format, scan, scaling;
    unsigned samples, quality, usage, buffers;
    uintptr_t window;
    int windowed;
    unsigned effect, flags;
} SwapDesc;
_Static_assert(sizeof(SwapDesc) == 72 && offsetof(SwapDesc,window) == 48, "DXGI swap descriptor");
typedef struct {
    Object base;
    SwapDesc desc;
    D3DTexture *texture;
    // The current texture owns this invariant device. Resize creates the
    // next texture before dropping the old one. GetDevice must never read
    // through the replaceable texture pointer while a resize is in flight.
    Object *device;
    Object *factory;
    uintptr_t dc;
    unsigned frames;
    unsigned char busy;
} Swap;
static const Guid swap_id = {0x310d36a0,0xd2e7,0x4c0a,{0xaa,4,0x6a,0x9d,0x23,0xb8,0x88,0x6a}};

static Hr swap_query(Swap *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid,&unknown) && !matches(iid,&object) && !matches(iid,&subobject_id) &&
        !matches(iid,&swap_id)) return NO_INTERFACE;
    retain(&s->base);
    *out = s;
    return 0;
}
static unsigned swap_release(Swap *s) {
    unsigned n = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        tex_release(s->texture);
        ((unsigned (*)(Object *))s->factory->methods[2])(s->factory);
        HeapFree(GetProcessHeap(),0,s);
    }
    return n;
}
static Hr swap_factory(Swap *s, const Guid *iid, void **out) {
    return query(s->factory,iid,out);
}
static Hr swap_device(Swap *s, const Guid *iid, void **out) {
    return device_query(s->device,iid,out);
}
static Hr swap_buffer(Swap *s, unsigned index, const Guid *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    Hr result = tex_query(s->texture,iid,out);
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return result;
}
static Hr swap_present(Swap *s, unsigned sync, unsigned flags) {
    GFX_COUNT(GS_DXGI_PRESENT);
    if (sync > 4 || (flags & ~1u)) return INVALID_CALL;
    if (sync) return UNSUPPORTED; // No retrace scheduler yet.
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    Hr hr = device_error((D3DDevice *)s->device);
    int w,h,pitch;
    void *token = WxeGetSurface(s->desc.window) == s->dc ? wxe_begin_present(s->dc) : NULL;
    uint32_t *dst = token ? wxe_dc_pixels(s->dc,&w,&h,&pitch) : NULL;
    if (!dst || w <= 0 || h <= 0) hr = INVALID_CALL;
    if (!hr && !(flags & 1)) {
        CpuSurface *src = s->texture->storage;
        if (!tex_acquire(src,TEX_RENDER)) hr = INVALID_CALL;
        else {
            for (int y=0; y<h; ++y) {
                unsigned sy = (uint64_t)y * src->desc.height / h;
                const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)sy * src->pitch);
                uint32_t *row = dst + (ptrdiff_t)y * pitch;
                for (int x=0; x<w; ++x) {
                    uint32_t pixel = line[(uint64_t)x * src->desc.width / w];
                    if (dx_linear_format(src->desc.format) == DX_RGBA8)
                        pixel = (pixel & 0xff00u) | ((pixel & 255) << 16) | ((pixel >> 16) & 255);
                    row[x] = pixel | 0xff000000u;
                }
            }
            tex_finish(src,TEX_RENDER);
            wxe_dc_dirty(s->dc);
            if (!wxe_dc_present(s->dc)) hr = INVALID_CALL;
            if (!hr) __atomic_add_fetch(&s->frames,1,__ATOMIC_RELEASE);
        }
    }
    wxe_end_present(token);
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return hr;
}
static Hr swap_desc(Swap *s, SwapDesc *out) {
    if (!out || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    *out = s->desc;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return 0;
}
static Hr swap_allocate(Swap *s, unsigned w, unsigned h, unsigned fmt) {
    int width,height,pitch;
    if (!wxe_dc_pixels(s->dc,&width,&height,&pitch) || width <= 0 || height <= 0) return INVALID_CALL;
    if (!w) w = width;
    if (!h) h = height;
    unsigned bind = TEX_RTV | ((s->desc.usage & 0x10) ? TEX_SRV : 0);
    D3DTextureDesc desc = {w,h,1,1,fmt,1,0,TEX_DEFAULT,bind,0,0};
    void *next = NULL;
    Hr hr = d3d_texture(s->device,&desc,NULL,&next);
    if (!hr) {
        D3DTexture *prev = s->texture;
        s->texture = next;
        s->desc.width = w;
        s->desc.height = h;
        s->desc.format = fmt;
        if (prev) tex_release(prev);
    }
    return hr;
}
static Hr swap_resize(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags) {
    if (buffers > 1 || (fmt && !dx_color_format(fmt)) || flags) return UNSUPPORTED;
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    Hr hr = __atomic_load_n(&s->texture->base.refs,__ATOMIC_ACQUIRE) == 1 ?
        swap_allocate(s,w,h,fmt ? fmt : s->desc.format) : INVALID_CALL;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return hr;
}
static Hr swap_fullscreen(Swap *s, int *out, void **monitor) {
    (void)s;
    if (!out) return INVALID_CALL;
    *out = 0;
    if (monitor) *monitor = NULL;
    return 0;
}
static Hr swap_count(Swap *s, unsigned *out) {
    if (!out) return INVALID_CALL;
    *out = __atomic_load_n(&s->frames,__ATOMIC_ACQUIRE);
    return 0;
}
static const void *const swap_methods[] = {
    swap_query,retain,swap_release,private_data,private_interface,read_data,swap_factory,
    swap_device,swap_present,swap_buffer,d3d_unsupported,swap_fullscreen,swap_desc,swap_resize,
    d3d_unsupported,d3d_unsupported,d3d_unsupported,swap_count
};
static Hr swapchain(Object *f, void *raw, void *desc, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    Object *device = raw;
    // A factory accepts IDXGIDevice as well as the D3D interface. Retain
    // the canonical device through the swap texture, never the tear-off.
    if (device && device->methods == dx_device_methods)
        device = &dx_owner(device)->base;
    SwapDesc *d = desc;
    if (!device || !d || !d->window || (device->methods != d3d_device_methods && !is_ten(device))) return INVALID_CALL;
    // The single buffer is preserved across Present. This also supplies
    // the sequential model's content guarantee without a buffer rotation.
    if (!d->windowed || !dx_color_format(d->format) || d->effect > 1 || d->flags || d->samples != 1 ||
        d->quality || d->buffers != 1 || (d->usage & ~0x10u) != 0x20) return UNSUPPORTED;
    uintptr_t dc = WxeGetSurface(d->window);
    if (!dc) return INVALID_CALL;
    Swap *s = HeapAlloc(GetProcessHeap(),8,sizeof(*s));
    if (!s) return NO_MEMORY;
    s->base = (Object){swap_methods,1};
    s->desc = *d;
    s->dc = dc;
    s->device = device;
    Hr hr = swap_allocate(s,d->width,d->height,d->format);
    if (hr) { HeapFree(GetProcessHeap(),0,s); return hr; }
    retain(f);
    s->factory = f;
    *out = s;
    return 0;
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
    hr = swapchain(dx_factory_of((DxBackend *)((D3DDevice *)dev)->adapter),dev,desc,swap);
    if (!hr && selected) *selected = level;
    if (!hr && context) *context = ctx;
    else if (ctx) ctx_release(ctx);
    if (!hr && device) *device = dev;
    else release(dev);
    return hr;
}
