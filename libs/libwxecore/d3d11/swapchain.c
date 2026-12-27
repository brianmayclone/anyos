// SPDX-License-Identifier: MIT
// IDXGISwapChain to IDXGISwapChain3: identity, descriptions and small settings.
#include "swapchain.h"
#include "factory.h"
#include "provider.h"
#include "queue_buffers.h"
#include "swap_buffers.h"
#include "swap_present.h"

__declspec(dllimport) uintptr_t GetCurrentProcess(void);
__declspec(dllimport) int DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, unsigned, int, unsigned);
__declspec(dllimport) int CloseHandle(uintptr_t);
__declspec(dllimport) unsigned WaitForSingleObject(uintptr_t, unsigned);
__declspec(dllimport) int ReleaseSemaphore(uintptr_t, int, int *);

static const Guid swap_id = {0x310d36a0,0xd2e7,0x4c0a,{0xaa,4,0x6a,0x9d,0x23,0xb8,0x88,0x6a}};
static const Guid swap2_id = {0xa8be2ac4,0x199f,0x4946,{0xb3,0x31,0x79,0x59,0x9f,0xb9,0x8d,0xe7}};
static const Guid swap3_id = {0x94d99bdb,0xf1f8,0x4ab0,{0xb2,0x36,0x7d,0xa0,0x17,0x0e,0xda,0xb1}};
static const Guid swap1_id = {0x790a45f7,0x0d42,0x4876,{0x98,0x3a,0x0a,0x55,0xcf,0xe6,0xf4,0xaa}};
static Hr swap_query(Swap *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!guid_equal(iid,&iid_unknown) && !guid_equal(iid,&iid_dxgi_object) && !guid_equal(iid,&iid_subobject) &&
        !guid_equal(iid,&swap_id) && !guid_equal(iid,&swap1_id) &&
        !guid_equal(iid,&swap2_id) && !guid_equal(iid,&swap3_id)) return NO_INTERFACE;
    com_retain(&s->base);
    *out = s;
    return 0;
}
static unsigned swap_release(Swap *s) {
    unsigned n = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        tex_release(s->texture);
        swap_drop_ring(s);
        if (s->front) com_release(&s->front->base);
        swap_drop_real(s);
        real_release(s->context);
        real_release(s->real);
        queue_buffers_drop(s->drawn);
        real_release(s->queue);
        if (s->waitable) CloseHandle(s->waitable);
        ((unsigned (*)(Object *))s->factory->methods[2])(s->factory);
        HeapFree(GetProcessHeap(),0,s);
    }
    return n;
}
static Hr swap_factory(Swap *s, const Guid *iid, void **out) {
    return factory_query(s->factory,iid,out);
}
static Hr swap_device(Swap *s, const Guid *iid, void **out) {
    if (s->queue) return queue_buffers_device(s->queue,iid,out);
    return s->real ? REAL(s->real,COM_QUERY,const Guid *,void **)(s->real,iid,out)
                   : device_query(s->device,iid,out);
}
static Hr swap_desc(Swap *s, SwapDesc *out) {
    if (!out || __atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    *out = s->desc;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return 0;
}
// A window that covers the screen takes the place of the exclusive mode.
static Hr swap_set_fullscreen(Swap *s, int on, void *output) {
    (void)s;
    if (!on) return output ? INVALID_CALL : 0;
    return (Hr)0x887a0022; // DXGI_ERROR_NOT_CURRENTLY_AVAILABLE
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
// IDXGISwapChain2. The whole buffer is the source, and there is no transform
// beside the visual's own.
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
// The number of frames that may be on their way at a time. The semaphore holds
// what is left of them.
static Hr swap_set_latency(Swap *s, unsigned frames) {
    if (!s->waitable || !frames || frames > SWAP_LATENCY) return INVALID_CALL;
    if (__atomic_test_and_set(&s->busy,__ATOMIC_ACQUIRE)) return INVALID_CALL;
    if (frames > s->latency) ReleaseSemaphore(s->waitable,(int)(frames - s->latency),NULL);
    for (unsigned i = frames; i < s->latency; ++i) WaitForSingleObject(s->waitable,0);
    s->latency = frames;
    __atomic_clear(&s->busy,__ATOMIC_RELEASE);
    return 0;
}
static Hr swap_latency(Swap *s, unsigned *out) {
    if (!s->waitable || !out) return INVALID_CALL;
    *out = s->latency;
    return 0;
}
// The caller closes the handle it gets.
static uintptr_t swap_waitable(Swap *s) {
    uintptr_t copy = 0;
    if (!s->waitable || !DuplicateHandle(GetCurrentProcess(),s->waitable,GetCurrentProcess(),&copy,0,0,2)) return 0;
    return copy;
}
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
// IDXGISwapChain3. Direct3D 11 always draws into buffer 0, Direct3D 12 into one
// after the other. The desktop shows sRGB, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709.
static unsigned swap_index(Swap *s) { return s->drawn ? queue_buffers_index(s->drawn) : 0; }
static Hr swap_color_support(Swap *s, unsigned space, unsigned *out) {
    (void)s;
    if (!out) return INVALID_CALL;
    *out = !space;
    return 0;
}
static Hr swap_set_color(Swap *s, unsigned space) { (void)s; return space ? INVALID_CALL : 0; }
const void *const swap_methods[] = {
    swap_query,com_retain,swap_release,com_set_data,com_set_interface,com_get_data,swap_factory,
    swap_device,swap_present,swap_buffer,swap_set_fullscreen,swap_fullscreen,swap_desc,swap_resize,
    com_unsupported,com_unsupported,com_unsupported,swap_count,
    swap_desc1,swap_fullscreen_desc,swap_window,swap_core_window,swap_present1,swap_mono,
    swap_output,swap_set_background,swap_background,swap_set_rotation,swap_rotation,
    swap_set_source,swap_source,swap_set_latency,swap_latency,swap_waitable,swap_set_matrix,swap_matrix,
    swap_index,swap_color_support,swap_set_color,swap_resize1
};
