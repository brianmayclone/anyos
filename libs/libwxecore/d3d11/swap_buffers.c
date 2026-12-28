// SPDX-License-Identifier: MIT
#include "swap_buffers.h"
#include "device.h"
#include "provider.h"
#include "queue_buffers.h"
#include "window_pixels.h"

int swap_flips(const Swap *s) { return s->desc.effect >= 3; }
void swap_drop_ring(Swap *s) {
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) {
        if (s->older[i]) tex_release(s->older[i]);
        if (s->ring[i]) com_release(&s->ring[i]->base);
        s->older[i] = NULL;
        s->ring[i] = NULL;
    }
    s->turn = 0;
}
void swap_drop_real(Swap *s) {
    real_release(s->target);
    real_release(s->staging);
    s->target = s->staging = NULL;
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) {
        real_release(s->earlier[i]);
        s->earlier[i] = NULL;
    }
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
Hr swap_real_turn(Swap *s) {
    unsigned last = s->desc.buffers - 1;
    if (!swap_flips(s) || !s->earlier[last]) return 0;
    Hr hr = s->earlier[0] ? 0 : swap_real_make(s,&s->earlier[0]);
    if (hr) return hr;
    real_copy(s->context,s->earlier[0],s->target);
    for (unsigned i = 0; i < last; ++i) real_copy(s->context,i ? s->earlier[i] : s->target,s->earlier[i + 1]);
    real_copy(s->context,s->earlier[last],s->earlier[0]);
    return 0;
}
void swap_attach(D3DTexture *texture, CpuSurface *store) {
    CpuSurface *old = texture->storage;
    com_retain(&store->base);
    texture->storage = store;
    com_release(&old->base);
}
Hr swap_buffer(Swap *s, unsigned index, const Guid *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    // The copy models draw into buffer 0 only.
    if (index >= (swap_flips(s) ? s->desc.buffers : 1u) || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    if (s->drawn) {
        Hr hr = queue_buffers_get(s->drawn,index,iid,out);
        __atomic_clear(&s->busy,__ATOMIC_RELEASE);
        return hr;
    }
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
Hr swap_allocate(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt) {
    if (s->desc.window) {
        int width,height,pitch;
        // A zero extent means the client area as it is now. The pixels follow
        // a new size of the window only with the next frame.
        wxe_dc_fit(s->dc);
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
    QueueBuffers *drawn = NULL;
    if (s->queue && (hr = queue_buffers_make(s->queue,buffers,w,h,fmt,&drawn))) {
        tex_release(next);
        return hr;
    }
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
        com_retain(&ring[0]->base);
        SurfaceDesc store = {w,h,fmt,1,0};
        for (unsigned i = 1; i < buffers && !hr; ++i) {
            void *one = NULL;
            hr = WxeCreateSoftwareSurface(&store,&one);
            ring[i] = one;
        }
        if (hr) {
            for (unsigned i = 0; i < buffers; ++i) if (ring[i]) com_release(&ring[i]->base);
            tex_release(next);
            real_release(target);
            real_release(staging);
            queue_buffers_drop(drawn);
            return hr;
        }
        swap_drop_ring(s);
        for (unsigned i = 0; i < buffers; ++i) s->ring[i] = ring[i];
    }
    swap_drop_real(s);
    s->target = target;
    s->staging = staging;
    queue_buffers_drop(s->drawn);
    s->drawn = drawn;
    D3DTexture *prev = s->texture;
    s->texture = next;
    s->desc.width = w;
    s->desc.height = h;
    s->desc.format = fmt;
    s->desc.buffers = buffers;
    if (prev) tex_release(prev);
    return 0;
}
Hr swap_resize(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags) {
    int flips = swap_flips(s);
    if ((fmt && !dx_color_format(fmt)) || (flags & ~(flips ? 2u | SWAP_WAITABLE : 2u)))
        return UNSUPPORTED;
    if ((flags ^ s->desc.flags) & SWAP_WAITABLE) return INVALID_CALL; // decided at creation
    if ((flips && buffers == 1) || buffers > SWAP_BUFFERS) return INVALID_CALL;
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    // A composition chain keeps its previous size for a zero extent.
    if (!s->desc.window) {
        if (!w) w = s->desc.width;
        if (!h) h = s->desc.height;
    }
    int held = __atomic_load_n(&s->texture->base.refs,__ATOMIC_ACQUIRE) != 1 || real_held(s->target) ||
               queue_buffers_held(s->drawn);
    for (unsigned i = 0; i < SWAP_BUFFERS; ++i) held |= real_held(s->earlier[i]);
    for (unsigned i = 1; i < SWAP_BUFFERS; ++i)
        held |= s->older[i] && __atomic_load_n(&s->older[i]->base.refs,__ATOMIC_ACQUIRE) != 1;
    Hr hr = !held ?
        swap_allocate(s,buffers ? buffers : s->desc.buffers,w,h,fmt ? fmt : s->desc.format) : INVALID_CALL;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return hr;
}
Hr swap_resize1(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags,
                       const unsigned *nodes, void *const *queues) {
    // Direct3D 12 names a queue for every buffer. There is one node, and the
    // chain keeps the queue it was made with.
    (void)nodes;
    for (unsigned i = 0; s->queue && queues && i < (buffers ? buffers : s->desc.buffers); ++i) {
        Object *queue = queue_of(queues[i]);
        real_release(queue);
        if (queue != s->queue) return queue ? UNSUPPORTED : INVALID_CALL;
    }
    return swap_resize(s,buffers,w,h,fmt,flags);
}
