// SPDX-License-Identifier: MIT
#include "swap_present.h"
#include "device.h"
#include "provider.h"
#include "queue_buffers.h"
#include "swap_buffers.h"
#include "../dcomp/scene.h"
#include "../graphics_stats.h"
#include "window_pixels.h"

__declspec(dllimport) uint64_t GetTickCount64(void);
__declspec(dllimport) void Sleep(unsigned);
__declspec(dllimport) int ReleaseSemaphore(uintptr_t, int, int *);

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
static Hr swap_blit(Swap *s, CpuSurface *src) {
    int w,h,pitch;
    if (src) wxe_dc_fit(s->dc);
    void *token = WxeGetSurface(s->desc.window) == s->dc ? wxe_begin_present(s->dc) : NULL;
    uint32_t *dst = token ? wxe_dc_pixels(s->dc,&w,&h,&pitch) : NULL;
    Hr hr = !dst || w <= 0 || h <= 0 ? INVALID_CALL : 0;
    if (!hr && src) {
        // DXGI_SCALING_NONE anchors the frame at the top left corner.
        int fit = s->stretch != 1, rgba = cpu_surface_rgba(src);
        for (int y=0; y<h; ++y) {
            unsigned sy = fit ? (uint64_t)y * src->desc.height / h : (unsigned)y;
            uint32_t *row = dst + (ptrdiff_t)y * pitch;
            if (sy >= src->desc.height) break;
            const uint32_t *line = (const uint32_t *)(src->pixels + (size_t)sy * src->pitch);
            for (int x=0; x<w; ++x) {
                unsigned sx = fit ? (uint64_t)x * src->desc.width / w : (unsigned)x;
                if (sx >= src->desc.width) break;
                row[x] = BGRA_PIXEL(rgba,line[sx]) | 0xff000000u;
            }
        }
        wxe_dc_dirty(s->dc);
        if (!wxe_dc_present(s->dc)) hr = INVALID_CALL;
    }
    wxe_end_present(token);
    return hr;
}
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
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    int drawn = 0; // the buffers have a whole frame, whether the window took it or not
    Hr hr = s->queue ? queue_buffers_error(s->queue) : s->real ? REAL(s->real,DEV_REMOVED)(s->real) : device_error((D3DDevice *)s->device);
    if (!hr && (flags & 1)) hr = s->desc.window ? swap_blit(s,NULL) : 0;
    else if (!hr) {
        swap_pace(s,sync);
        CpuSurface *src = s->texture->storage;
        if (!tex_acquire(src,TEX_RENDER)) hr = INVALID_CALL;
        else {
            // Direct3D 12 buffers are whole frames, rectangles are only a hint.
            hr = s->drawn ? queue_buffers_fetch(s->drawn,src) : swap_complete(s,src,info);
            if (!hr && s->real) {
                int part = info && s->front && s->front->desc.width == src->desc.width &&
                           s->front->desc.height == src->desc.height && s->front->desc.format == src->desc.format;
                hr = real_fetch(s->context,s->target,s->staging,src,
                                part ? info->rects : NULL,part ? info->dirty : 0);
                if (!hr) hr = swap_real_turn(s);
            }
            drawn = !hr;
            // A window that gets another size in between refuses the frame.
            // It fits at the next try.
            if (drawn && s->desc.window)
                for (int tries = 0; (hr = swap_blit(s,src)) && tries < 3; ++tries) {}
            tex_finish(src,TEX_RENDER);
        }
        // The next frame may only bring its changes, and the rest is from this one.
        if (drawn) {
            if (flips) {
                comp_lock();
                CpuSurface *old = s->front, *next;
                s->turn = (s->turn + 1) % s->desc.buffers;
                next = s->ring[s->turn];
                com_retain(&next->base);
                s->texture->storage = next;
                s->front = src; // takes over the texture's reference
                for (unsigned i = 1; i < s->desc.buffers; ++i)
                    if (s->older[i]) swap_attach(s->older[i],s->ring[(s->turn + i) % s->desc.buffers]);
                if (!s->desc.window) compose_swap(s);
                comp_unlock();
                if (old) com_release(&old->base);
            }
            __atomic_add_fetch(&s->frames,1,__ATOMIC_RELEASE);
            // The work on this frame has ended, also when the window refused it.
            // The next one may begin.
            if (s->waitable) ReleaseSemaphore(s->waitable,1,NULL);
        }
    }
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return hr;
}
Hr swap_present(Swap *s, unsigned sync, unsigned flags) {
    return swap_show(s,sync,flags,NULL);
}
Hr swap_present1(Swap *s, unsigned sync, unsigned flags, const PresentInfo *info) {
    return info ? swap_show(s,sync,flags,info) : INVALID_CALL;
}
