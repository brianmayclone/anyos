// SPDX-License-Identifier: MIT
// Windowed DXGI presentation and swap chains for DirectComposition. The
// texture and window DC use independent strides. A chain with an HWND presents
// there, a composition chain hands its front buffer to the visuals in dcomp.h.
#pragma once
__declspec(dllimport) uintptr_t WxeGetSurface(uintptr_t);
uint32_t *wxe_dc_pixels(uintptr_t, int *, int *, int *);
void *wxe_begin_present(uintptr_t);
void wxe_end_present(void *);
void wxe_dc_dirty(uintptr_t);
void wxe_dc_fit(uintptr_t);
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
    unsigned width, height, format;
    int stereo;
    unsigned samples, quality, usage, buffers, scaling, effect, alpha, flags;
} SwapDesc1;
_Static_assert(sizeof(SwapDesc1) == 48, "DXGI 1.2 swap descriptor");
typedef struct {
    unsigned dirty;
    const int *rects; // left, top, right, bottom
    const int *scroll, *offset;
} PresentInfo;
_Static_assert(sizeof(PresentInfo) == 32, "DXGI present parameters");
enum { SWAP_BUFFERS = 16, ALPHA_PREMULTIPLIED = 1, ALPHA_STRAIGHT = 2, ALPHA_IGNORE = 3 };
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
    // Flip model. The texture is always buffer 0 and moves to the oldest
    // store after each frame. The other buffers follow in order, so the last
    // one holds the frame just shown. The composition lock guards the front.
    unsigned alpha, stretch, turn;
    float background[4];
    CpuSurface *ring[SWAP_BUFFERS], *front;
    D3DTexture *older[SWAP_BUFFERS]; // made on request, index 0 is unused
    uint64_t shown;
    // A device of another library draws into textures of its own (d3d_real.h).
    // Its frames are read back into the stores above, on a private device.
    Object *real, *context, *target, *staging;
    Object *earlier[SWAP_BUFFERS]; // like older
} Swap;
static void swap_lock(void);
static void swap_unlock(void);
static void compose_swap(Swap *);
static int swap_flips(const Swap *s) { return s->desc.effect >= 3; }
static void drop_ring(Swap *s) {
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) {
        if (s->older[i]) tex_release(s->older[i]);
        if (s->ring[i]) release(&s->ring[i]->base);
        s->older[i] = NULL;
        s->ring[i] = NULL;
    }
    s->turn = 0;
}
static void swap_drop_real(Swap *s) {
    real_release(s->target);
    real_release(s->staging);
    s->target = s->staging = NULL;
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) {
        real_release(s->earlier[i]);
        s->earlier[i] = NULL;
    }
}
static const Guid swap_id = {0x310d36a0,0xd2e7,0x4c0a,{0xaa,4,0x6a,0x9d,0x23,0xb8,0x88,0x6a}};

static const Guid swap2_id = {0xa8be2ac4,0x199f,0x4946,{0xb3,0x31,0x79,0x59,0x9f,0xb9,0x8d,0xe7}};
static const Guid swap3_id = {0x94d99bdb,0xf1f8,0x4ab0,{0xb2,0x36,0x7d,0xa0,0x17,0x0e,0xda,0xb1}};
static const Guid swap1_id = {0x790a45f7,0x0d42,0x4876,{0x98,0x3a,0x0a,0x55,0xcf,0xe6,0xf4,0xaa}};
static Hr swap_query(Swap *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid,&unknown) && !matches(iid,&object) && !matches(iid,&subobject_id) &&
        !matches(iid,&swap_id) && !matches(iid,&swap1_id) &&
        !matches(iid,&swap2_id) && !matches(iid,&swap3_id)) return NO_INTERFACE;
    retain(&s->base);
    *out = s;
    return 0;
}
static unsigned swap_release(Swap *s) {
    unsigned n = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        tex_release(s->texture);
        drop_ring(s);
        if (s->front) release(&s->front->base);
        swap_drop_real(s);
        real_release(s->context);
        real_release(s->real);
        ((unsigned (*)(Object *))s->factory->methods[2])(s->factory);
        HeapFree(GetProcessHeap(),0,s);
    }
    return n;
}
static Hr swap_factory(Swap *s, const Guid *iid, void **out) {
    return query(s->factory,iid,out);
}
static Hr swap_device(Swap *s, const Guid *iid, void **out) {
    return s->real ? REAL(s->real,COM_QUERY,const Guid *,void **)(s->real,iid,out)
                   : device_query(s->device,iid,out);
}
static Hr swap_real_make(Swap *s, Object **out) {
    return real_texture(s->real,s->desc.width,s->desc.height,s->desc.format,TEX_DEFAULT,TEX_RTV | TEX_SRV,0,out);
}
// Buffer 0 keeps the frame just drawn as long as nobody looks at the others.
// The first look makes all of them, and from then on the contents rotate.
static Hr swap_real_buffer(Swap *s, unsigned index, const Guid *iid, void **out) {
    for (unsigned i = 1; index && i < s->desc.buffers; ++i) {
        if (s->earlier[i]) continue;
        Hr hr = swap_real_make(s,&s->earlier[i]);
        if (hr) return hr;
        real_copy(s->context,s->earlier[i],s->target);
    }
    Object *buffer = index ? s->earlier[index] : s->target;
    return REAL(buffer,COM_QUERY,const Guid *,void **)(buffer,iid,out);
}
// After a frame every buffer takes the content of the next one, and the last
// one the frame. The spare texture is at index 0.
static Hr swap_real_turn(Swap *s) {
    unsigned last = s->desc.buffers - 1;
    if (!swap_flips(s) || !s->earlier[last]) return 0;
    Hr hr = s->earlier[0] ? 0 : swap_real_make(s,&s->earlier[0]);
    if (hr) return hr;
    real_copy(s->context,s->earlier[0],s->target);
    for (unsigned i = 0; i < last; ++i) real_copy(s->context,i ? s->earlier[i] : s->target,s->earlier[i + 1]);
    real_copy(s->context,s->earlier[last],s->earlier[0]);
    return 0;
}
static void swap_attach(D3DTexture *texture, CpuSurface *store) {
    CpuSurface *old = texture->storage;
    retain(&store->base);
    texture->storage = store;
    release(&old->base);
}
static Hr swap_buffer(Swap *s, unsigned index, const Guid *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index >= s->desc.buffers || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    if (s->real) {
        Hr hr = swap_real_buffer(s,index,iid,out);
        __atomic_clear(&s->busy,__ATOMIC_RELEASE);
        return hr;
    }
    D3DTexture *texture = index ? s->older[index] : s->texture;
    Hr result = 0;
    if (!texture) {
        void *made = NULL;
        result = d3d_texture(s->device,&s->texture->desc,NULL,&made);
        if (!result) {
            texture = s->older[index] = made;
            swap_attach(texture,s->ring[(s->turn + index) % s->desc.buffers]);
        }
    }
    if (!result) result = tex_query(texture,iid,out);
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return result;
}
// Pixels outside the dirty rectangles keep the previous frame. The buffer
// itself still holds an older one, so complete it from the front buffer.
static Hr swap_complete(Swap *s, CpuSurface *back, const PresentInfo *info) {
    unsigned w = back->desc.width, h = back->desc.height;
    if (!info || (!info->dirty && !info->scroll)) return 0;
    if (info->scroll || info->offset) return UNSUPPORTED;
    if (!info->rects) return INVALID_CALL;
    for (unsigned i = 0; i < info->dirty; ++i) {
        const int *r = info->rects + i * 4;
        if (r[0] < 0 || r[1] < 0 || r[0] > r[2] || r[1] > r[3] ||
            (unsigned)r[2] > w || (unsigned)r[3] > h) return INVALID_CALL;
    }
    CpuSurface *old = s->front;
    if (!old || old->desc.width != w || old->desc.height != h ||
        old->desc.format != back->desc.format) return 0;
    for (unsigned y = 0; y < h; ++y) {
        uint32_t *to = (uint32_t *)(back->pixels + (size_t)y * back->pitch);
        const uint32_t *from = (const uint32_t *)(old->pixels + (size_t)y * old->pitch);
        for (unsigned x = 0; x < w;) {
            // Find the next run that no rectangle covers.
            unsigned end = w, inside = 0;
            for (unsigned i = 0; i < info->dirty; ++i) {
                const int *r = info->rects + i * 4;
                if ((int)y < r[1] || (int)y >= r[3]) continue;
                if (x >= (unsigned)r[0] && x < (unsigned)r[2]) {
                    if ((unsigned)r[2] > inside) inside = r[2];
                } else if ((unsigned)r[0] > x && (unsigned)r[0] < end && r[0] < r[2]) end = r[0];
            }
            if (inside) x = inside;
            else {
                __builtin_memcpy(to + x, from + x, (size_t)(end - x) * 4);
                x = end;
            }
        }
    }
    return 0;
}
static uint32_t swap_pixel(const CpuSurface *s, uint32_t pixel) {
    if (dx_linear_format(s->desc.format) == DX_RGBA8)
        pixel = (pixel & 0xff00ff00u) | ((pixel & 255) << 16) | ((pixel >> 16) & 255);
    return pixel;
}
static Hr swap_blit(Swap *s, CpuSurface *src) {
    int w,h,pitch;
    if (src) wxe_dc_fit(s->dc);
    void *token = WxeGetSurface(s->desc.window) == s->dc ? wxe_begin_present(s->dc) : NULL;
    uint32_t *dst = token ? wxe_dc_pixels(s->dc,&w,&h,&pitch) : NULL;
    Hr hr = !dst || w <= 0 || h <= 0 ? INVALID_CALL : 0;
    if (!hr && src) {
        // DXGI_SCALING_NONE anchors the frame at the top left corner.
        int fit = s->stretch != 1;
        for (int y=0; y<h; ++y) {
            unsigned sy = fit ? (uint64_t)y * src->desc.height / h : (unsigned)y;
            uint32_t *row = dst + (ptrdiff_t)y * pitch;
            if (sy >= src->desc.height) break;
            const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)sy * src->pitch);
            for (int x=0; x<w; ++x) {
                unsigned sx = fit ? (uint64_t)x * src->desc.width / w : (unsigned)x;
                if (sx >= src->desc.width) break;
                row[x] = swap_pixel(src,line[sx]) | 0xff000000u;
            }
        }
        wxe_dc_dirty(s->dc);
        if (!wxe_dc_present(s->dc)) hr = INVALID_CALL;
    }
    wxe_end_present(token);
    return hr;
}
__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) void Sleep(unsigned);
// There is no retrace signal. Space synchronized frames by the refresh
// period, measured from the previous frame of the same chain.
static void swap_pace(Swap *s, unsigned sync) {
    uint64_t now = GetTickCount64(), due = s->shown + sync * 50u / 3;
    if (sync && s->shown && due > now) Sleep((unsigned)(due - now));
    s->shown = GetTickCount64();
}
static Hr swap_show(Swap *s, unsigned sync, unsigned flags, const PresentInfo *info) {
    GFX_COUNT(GS_DXGI_PRESENT);
    int flips = swap_flips(s);
    // TEST. The flip model also accepts RESTART and DO_NOT_WAIT, since no
    // frame is ever queued.
    if (sync > 4 || (flags & ~(flips ? 13u : 1u))) return INVALID_CALL;
    if (sync && !flips) return UNSUPPORTED;
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    Hr hr = s->real ? REAL(s->real,DEV_REMOVED)(s->real) : device_error((D3DDevice *)s->device);
    if (!hr && (flags & 1)) hr = s->desc.window ? swap_blit(s,NULL) : 0;
    else if (!hr) {
        if (flips) swap_pace(s,sync);
        CpuSurface *src = s->texture->storage;
        if (!tex_acquire(src,TEX_RENDER)) hr = INVALID_CALL;
        else {
            hr = swap_complete(s,src,info);
            if (!hr && s->real) {
                int part = info && s->front && s->front->desc.width == src->desc.width &&
                           s->front->desc.height == src->desc.height && s->front->desc.format == src->desc.format;
                hr = real_fetch(s->context,s->target,s->staging,src,
                                part ? info->rects : NULL,part ? info->dirty : 0);
                if (!hr) hr = swap_real_turn(s);
            }
            if (!hr && s->desc.window) hr = swap_blit(s,src);
            tex_finish(src,TEX_RENDER);
        }
        if (!hr) {
            if (flips) {
                swap_lock();
                CpuSurface *old = s->front, *next;
                s->turn = (s->turn + 1) % s->desc.buffers;
                next = s->ring[s->turn];
                retain(&next->base);
                s->texture->storage = next;
                s->front = src; // takes over the texture's reference
                for (unsigned i = 1; i < s->desc.buffers; ++i)
                    if (s->older[i]) swap_attach(s->older[i],s->ring[(s->turn + i) % s->desc.buffers]);
                if (!s->desc.window) compose_swap(s);
                swap_unlock();
                if (old) release(&old->base);
            }
            __atomic_add_fetch(&s->frames,1,__ATOMIC_RELEASE);
        }
    }
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return hr;
}
static Hr swap_present(Swap *s, unsigned sync, unsigned flags) {
    return swap_show(s,sync,flags,NULL);
}
static Hr swap_present1(Swap *s, unsigned sync, unsigned flags, const PresentInfo *info) {
    return info ? swap_show(s,sync,flags,info) : INVALID_CALL;
}
static Hr swap_desc(Swap *s, SwapDesc *out) {
    if (!out || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    *out = s->desc;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return 0;
}
static Hr swap_allocate(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt) {
    if (s->desc.window) {
        int width,height,pitch;
        if (!wxe_dc_pixels(s->dc,&width,&height,&pitch) || width <= 0 || height <= 0) return INVALID_CALL;
        if (!w) w = width;
        if (!h) h = height;
    } else if (!w || !h) return INVALID_CALL;
    unsigned bind = ((s->desc.usage & 0x20) ? TEX_RTV : 0) | ((s->desc.usage & 0x10) ? TEX_SRV : 0);
    D3DTextureDesc desc = {w,h,1,1,fmt,1,0,TEX_DEFAULT,bind,0,0};
    void *next = NULL;
    Hr hr = d3d_texture(s->device,&desc,NULL,&next);
    if (hr) return hr;
    Object *target = NULL, *staging = NULL;
    if (s->real) {
        hr = real_texture(s->real,w,h,fmt,TEX_DEFAULT,TEX_RTV | TEX_SRV,0,&target);
        if (!hr) hr = real_texture(s->real,w,h,fmt,TEX_STAGING,0,TEX_READ,&staging);
        if (hr) {
            real_release(target);
            tex_release(next);
            return hr;
        }
    }
    if (swap_flips(s)) {
        CpuSurface *ring[SWAP_BUFFERS] = {((D3DTexture *)next)->storage};
        retain(&ring[0]->base);
        SurfaceDesc store = {w,h,fmt,1,0};
        for (unsigned i = 1; i < buffers && !hr; ++i) {
            void *one = NULL;
            hr = WxeCreateSoftwareSurface(&store,&one);
            ring[i] = one;
        }
        if (hr) {
            for (unsigned i = 0; i < buffers; ++i) if (ring[i]) release(&ring[i]->base);
            tex_release(next);
            real_release(target);
            real_release(staging);
            return hr;
        }
        drop_ring(s);
        for (unsigned i = 0; i < buffers; ++i) s->ring[i] = ring[i];
    }
    swap_drop_real(s);
    s->target = target;
    s->staging = staging;
    D3DTexture *prev = s->texture;
    s->texture = next;
    s->desc.width = w;
    s->desc.height = h;
    s->desc.format = fmt;
    s->desc.buffers = buffers;
    if (prev) tex_release(prev);
    return 0;
}
static Hr swap_resize(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags) {
    int flips = swap_flips(s);
    if ((!flips && buffers > 1) || (fmt && !dx_color_format(fmt)) || (flags & ~(flips ? 2u : 0u)))
        return UNSUPPORTED;
    if (flips && (buffers == 1 || buffers > SWAP_BUFFERS)) return INVALID_CALL;
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    // A composition chain keeps its previous size for a zero extent.
    if (!s->desc.window) {
        if (!w) w = s->desc.width;
        if (!h) h = s->desc.height;
    }
    int held = __atomic_load_n(&s->texture->base.refs,__ATOMIC_ACQUIRE) != 1 || real_held(s->target);
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) held |= real_held(s->earlier[i]);
    for (unsigned i = 1; i < SWAP_BUFFERS; ++i)
        held |= s->older[i] && __atomic_load_n(&s->older[i]->base.refs,__ATOMIC_ACQUIRE) != 1;
    Hr hr = !held ?
        swap_allocate(s,buffers ? buffers : s->desc.buffers,w,h,fmt ? fmt : s->desc.format) : INVALID_CALL;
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
static Hr swap_desc1(Swap *s, SwapDesc1 *out) {
    SwapDesc d;
    if (!out || swap_desc(s,&d)) return INVALID_CALL;
    *out = (SwapDesc1){d.width,d.height,d.format,0,d.samples,d.quality,d.usage,d.buffers,
                       s->stretch,d.effect,s->alpha,d.flags};
    return 0;
}
typedef struct { unsigned numerator, denominator, scan, scaling; int windowed; } FullscreenDesc;
static Hr swap_fullscreen_desc(Swap *s, FullscreenDesc *out) {
    if (!out || !s->desc.window) return INVALID_CALL;
    *out = (FullscreenDesc){s->desc.numerator,s->desc.denominator,s->desc.scan,s->desc.scaling,1};
    return 0;
}
static Hr swap_window(Swap *s, uintptr_t *out) {
    if (!out) return INVALID_CALL;
    *out = s->desc.window;
    return *out ? 0 : INVALID_CALL;
}
static Hr swap_core_window(Swap *s, const Guid *iid, void **out) {
    (void)s; (void)iid;
    if (out) *out = NULL;
    return INVALID_CALL;
}
static int swap_mono(Swap *s) { (void)s; return 0; }
static Hr swap_output(Swap *s, void **out) {
    (void)s;
    if (!out) return INVALID_CALL;
    *out = NULL; // not restricted
    return 0;
}
static Hr swap_set_background(Swap *s, const float *color) {
    if (!color) return INVALID_CALL;
    __builtin_memcpy(s->background,color,sizeof s->background);
    return 0;
}
static Hr swap_background(Swap *s, float *color) {
    if (!color) return INVALID_CALL;
    __builtin_memcpy(color,s->background,sizeof s->background);
    return 0;
}
static Hr swap_set_rotation(Swap *s, unsigned rotation) {
    (void)s;
    return rotation == 1 ? 0 : INVALID_CALL; // DXGI_MODE_ROTATION_IDENTITY
}
static Hr swap_rotation(Swap *s, unsigned *out) {
    (void)s;
    if (!out) return INVALID_CALL;
    *out = 1;
    return 0;
}
// IDXGISwapChain2. The whole buffer is the source, there is no waitable object
// (its flag is refused at creation) and no transform beside the visual's own.
static Hr swap_set_source(Swap *s, unsigned w, unsigned h) {
    if (!w || !h || w > s->desc.width || h > s->desc.height) return INVALID_CALL;
    return w == s->desc.width && h == s->desc.height ? 0 : UNSUPPORTED;
}
static Hr swap_source(Swap *s, unsigned *w, unsigned *h) {
    if (!w || !h) return INVALID_CALL;
    *w = s->desc.width;
    *h = s->desc.height;
    return 0;
}
static Hr swap_set_latency(Swap *s, unsigned frames) { (void)s; (void)frames; return INVALID_CALL; }
static Hr swap_latency(Swap *s, unsigned *out) { (void)s; (void)out; return INVALID_CALL; }
static uintptr_t swap_waitable(Swap *s) { (void)s; return 0; }
static const float swap_identity[6] = {1,0,0,1,0,0};
static Hr swap_set_matrix(Swap *s, const float *m) {
    if (!m || s->desc.window) return INVALID_CALL;
    for (int i = 0; i < 6; ++i) if (m[i] != swap_identity[i]) return UNSUPPORTED;
    return 0;
}
static Hr swap_matrix(Swap *s, float *m) {
    if (!m || s->desc.window) return INVALID_CALL;
    __builtin_memcpy(m,swap_identity,sizeof swap_identity);
    return 0;
}
// IDXGISwapChain3. Direct3D 11 always draws into buffer 0. The desktop shows
// sRGB, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709.
static unsigned swap_index(Swap *s) { (void)s; return 0; }
static Hr swap_color_support(Swap *s, unsigned space, unsigned *out) {
    (void)s;
    if (!out) return INVALID_CALL;
    *out = !space;
    return 0;
}
static Hr swap_set_color(Swap *s, unsigned space) { (void)s; return space ? INVALID_CALL : 0; }
static Hr swap_resize1(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags,
                       const unsigned *nodes, void *const *queues) {
    (void)nodes; (void)queues; // Direct3D 12 only
    return swap_resize(s,buffers,w,h,fmt,flags);
}
static const void *const swap_methods[] = {
    swap_query,retain,swap_release,private_data,private_interface,read_data,swap_factory,
    swap_device,swap_present,swap_buffer,d3d_unsupported,swap_fullscreen,swap_desc,swap_resize,
    d3d_unsupported,d3d_unsupported,d3d_unsupported,swap_count,
    swap_desc1,swap_fullscreen_desc,swap_window,swap_core_window,swap_present1,swap_mono,
    swap_output,swap_set_background,swap_background,swap_set_rotation,swap_rotation,
    swap_set_source,swap_source,swap_set_latency,swap_latency,swap_waitable,swap_set_matrix,swap_matrix,
    swap_index,swap_color_support,swap_set_color,swap_resize1
};
// DEVICE is one of this library, or REAL is one of another.
static Hr swap_create(Object *f, Object *device, Object *real, const SwapDesc *d, unsigned stretch,
                      unsigned alpha, void **out) {
    uintptr_t dc = d->window ? WxeGetSurface(d->window) : 0;
    if (d->window && !dc) return INVALID_CALL;
    Swap *s = HeapAlloc(GetProcessHeap(),8,sizeof(*s));
    if (!s) return NO_MEMORY;
    s->base = (Object){swap_methods,1};
    s->desc = *d;
    s->dc = dc;
    s->stretch = stretch;
    s->alpha = alpha;
    void *own = NULL;
    Hr hr = 0;
    if (real) {
        hr = wxe_builtin_device(&own);
        if (!hr) {
            device = own;
            ((D3DDevice *)own)->edge = 8192;
            REAL(real,COM_RETAIN)(real);
            s->real = real;
            s->context = real_context(real);
        }
    }
    s->device = device;
    if (!hr) hr = swap_allocate(s,d->buffers,d->width,d->height,d->format);
    if (own) release(own); // the texture keeps it
    if (hr) {
        real_release(s->context);
        real_release(s->real);
        HeapFree(GetProcessHeap(),0,s);
        return hr;
    }
    retain(f);
    s->factory = f;
    *out = s;
    return 0;
}
static Hr swapchain(Object *f, void *raw, void *desc, void **out) {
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
    if (device->methods != d3d_device_methods && !is_ten(device) && !(real = real_device(device))) return INVALID_CALL;
    // The single buffer is preserved across Present. This also supplies
    // the sequential model's content guarantee without a buffer rotation.
    if (!d->windowed || !dx_color_format(d->format) || d->effect > 1 || d->flags || d->samples != 1 ||
        d->quality || d->buffers != 1 || (d->usage & ~0x10u) != 0x20) {
        real_release(real);
        return UNSUPPORTED;
    }
    Hr hr = swap_create(f,device,real,d,0,0,out);
    real_release(real);
    return hr;
}
// The DXGI 1.2 entry points. The bit block transfer models keep their single
// preserved buffer, the flip models rotate between two and sixteen.
static Hr swap_create1(Object *f, void *raw, uintptr_t window, const SwapDesc1 *d,
                       const FullscreenDesc *full, void *output, void **out) {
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
    if (d->stereo || d->quality || d->samples != 1 || output || (full && !full->windowed) ||
        !dx_color_format(d->format) || d->format != dx_linear_format(d->format) ||
        (d->flags & ~2u) || (d->usage & ~0x30u) || (!flips && d->buffers != 1)) return UNSUPPORTED;
    SwapDesc old = {d->width,d->height,0,0,d->format,0,0,1,0,d->usage,d->buffers,window,1,d->effect,d->flags};
    if (full) {
        old.numerator = full->numerator;
        old.denominator = full->denominator;
        old.scan = full->scan;
        old.scaling = full->scaling;
    }
    Object *real = NULL;
    if (device->methods != d3d_device_methods && !is_ten(device) && !(real = real_device(device))) return INVALID_CALL;
    Hr hr = swap_create(f,device,real,&old,d->scaling,d->alpha,out);
    real_release(real);
    return hr;
}
static Hr swap_for_window(Object *f, void *device, uintptr_t window, const SwapDesc1 *d,
                          const FullscreenDesc *full, void *output, void **out) {
    if (out) *out = NULL;
    return window ? swap_create1(f,device,window,d,full,output,out) : INVALID_CALL;
}
static Hr swap_for_composition(Object *f, void *device, const SwapDesc1 *d, void *output, void **out) {
    return swap_create1(f,device,0,d,NULL,output,out);
}
static int factory_stereo(Object *f) { (void)f; return 0; }
static void factory_ignore(Object *f, unsigned cookie) { (void)f; (void)cookie; }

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
    hr = swapchain(dx_factory_of(backend),dev,desc,swap);
    if (!hr && selected) *selected = level;
    if (!hr && context) *context = ctx;
    else real_release(ctx);
    if (!hr && device) *device = dev;
    else real_release(dev);
    return hr;
}
