// SPDX-License-Identifier: MIT
#include "vn_instance.h"
#include "vn_renderer.h"
#include "vn_renderer_internal.h"
#include "vk_alloc.h"
// The renderer token is scoped to the calling address space. Each instance
// needs its own host Venus namespace even when both use the same GPU.
typedef uintptr_t (*instance_fn)(uintptr_t, uintptr_t, uintptr_t, unsigned, unsigned);
enum { WXE_VN_OPEN, WXE_VN_CLOSE, WXE_VN_MAP, WXE_VN_CONTROL, WXE_VN_MEMORY, WXE_VN_EXPORT_MEMORY, WXE_VN_IMPORT_MEMORY, WXE_VN_FREE = 8 };
struct wxe_renderer {
    struct vn_renderer base;
    struct vn_renderer_shmem_cache cache;
    HMODULE user32;
    instance_fn call;
    unsigned context;
};

unsigned wxe_import_resource(struct vn_renderer *r, HANDLE handle, uint64_t bytes, void **addr);
unsigned wxe_import_resource(struct vn_renderer *r, HANDLE handle, uint64_t bytes, void **addr) {
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    return w->call((uintptr_t)handle, bytes, (uintptr_t)addr, w->context, WXE_VN_IMPORT_MEMORY);
}

// Reuse command and reply storage only after the last in-flight Venus reference has been dropped.
// Device-memory objects and shared handles never enter this renderer cache.
static struct vn_renderer_shmem *wxe_create(struct vn_renderer *r, size_t size) {
    if (!size || size > 4194304)
        return NULL;
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    struct vn_renderer_shmem *m = vn_renderer_shmem_cache_get(&w->cache, size);
    if (m) {
        m->refcount = VN_REFCOUNT_INIT(1);
        return m;
    }
    m = calloc(1, sizeof(*m));
    if (!m)
        return NULL;
    m->mmap_ptr = (void *)w->call(size, (uintptr_t)&m->res_id, 0, w->context, WXE_VN_MAP);
    if (!m->mmap_ptr) {
        free(m);
        return NULL;
    }
    m->mmap_size = size;
    m->refcount = VN_REFCOUNT_INIT(1);
    return m;
}
// If the kernel refuses this, the mapping stays until the program ends.
static void wxe_give_back(struct vn_renderer *r, void *at, unsigned resource) {
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    w->call((uintptr_t)at, resource, 0, w->context, WXE_VN_FREE);
}
static void wxe_discard(struct vn_renderer *r, struct vn_renderer_shmem *m) {
    wxe_give_back(r, m->mmap_ptr, m->res_id);
    free(m);
}
static void wxe_free(struct vn_renderer *r, struct vn_renderer_shmem *m) {
    if (!vn_renderer_shmem_cache_add(&((struct wxe_renderer *)r)->cache, m))
        wxe_discard(r, m);
}
static VkResult wxe_bo_create(struct vn_renderer *r, VkDeviceSize size, vn_object_id id,
                              VkMemoryPropertyFlags flags, VkExternalMemoryHandleTypeFlags handles,
                              struct vn_renderer_bo **out) {
    const bool mapped = flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT;
    if (!id || (!mapped && !handles) ||
        (mapped && !(flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT)) || !size ||
        size > ((handles ? 64u : 256u) << 20))
        return VK_ERROR_MEMORY_MAP_FAILED;
    struct vn_renderer_bo *bo = calloc(1, sizeof(*bo));
    if (!bo)
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    bo->refcount = VN_REFCOUNT_INIT(1);
    bo->mmap_size = size;
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    if (handles) {
        bo->shared = (HANDLE)w->call(id, size, mapped, w->context, WXE_VN_EXPORT_MEMORY);
        if (bo->shared)
            bo->res_id = wxe_import_resource(r, bo->shared, size, &bo->mmap_ptr);
    } else {
        bo->mmap_ptr = (void *)w->call(size, (uintptr_t)&bo->res_id, id, w->context, WXE_VN_MEMORY);
    }
    bo->own = !handles;
    if (!bo->res_id || (mapped && !bo->mmap_ptr)) {
        if (bo->shared)
            CloseHandle(bo->shared);
        free(bo);
        return VK_ERROR_MEMORY_MAP_FAILED;
    }
    *out = bo;
    return VK_SUCCESS;
}
static bool wxe_bo_destroy(struct vn_renderer *r, struct vn_renderer_bo *bo) {
    if (bo->shared)
        CloseHandle(bo->shared);
    // Memory from a handle has one mapping for all instances of the program.
    if (bo->own)
        wxe_give_back(r, bo->mmap_ptr, bo->res_id);
    free(bo);
    return true;
}
static void *wxe_bo_map(struct vn_renderer *r, struct vn_renderer_bo *bo) { return bo->mmap_ptr; }
static void wxe_coherent_barrier(struct vn_renderer *r, struct vn_renderer_bo *bo,
                                 VkDeviceSize offset, VkDeviceSize size) {
    MemoryBarrier();
}
static VkResult wxe_wait(struct vn_renderer *r, const struct vn_renderer_wait *w) {
    return VK_ERROR_FEATURE_NOT_PRESENT;
}
static VkResult wxe_sync_create(struct vn_renderer *r, uint64_t initial, uint32_t flags,
                                struct vn_renderer_sync **out) {
    return VK_ERROR_FEATURE_NOT_PRESENT;
}
static void wxe_destroy(struct vn_renderer *r, const VkAllocationCallbacks *a) {
    vn_renderer_shmem_cache_fini(&((struct wxe_renderer *)r)->cache);
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    w->call(0, 0, 0, w->context, WXE_VN_CLOSE);
    FreeLibrary(w->user32);
    vk_free(a, r);
}
static VkResult wxe_submit(struct vn_renderer *r, const struct vn_renderer_submit *s) {
    struct wxe_renderer *w = (struct wxe_renderer *)r;
    for (unsigned i = 0; i < s->batch_count; i++) {
        const struct vn_renderer_submit_batch *b = s->batches + i;
        if (b->sync_count || b->ring_idx || b->cs_size > 140 ||
            !w->call((uintptr_t)b->cs_data, b->cs_size, 0, w->context, WXE_VN_CONTROL))
            return VK_ERROR_DEVICE_LOST;
    }
    return VK_SUCCESS;
}
#ifdef ANYOS_ONLY_A_CARD
// The program has another driver for the processor. It goes on to that one when
// this library offers no functions (libs/libwxecore/d3d11/card.c).
bool wxe_card(void);
bool wxe_card(void) {
    HMODULE graphics = GetModuleHandleA("wxegdi.dll");
    int (*card)(void) = graphics ? (void *)GetProcAddress(graphics, "WxeVulkanCard") : NULL;
    return card && card();
}
#endif
VkResult vn_renderer_create_virtgpu(struct vn_instance *i, const VkAllocationCallbacks *a,
                                    struct vn_renderer **out) {
    HMODULE h = LoadLibraryA("user32.dll");
    if (!h)
        return VK_ERROR_INITIALIZATION_FAILED;
    unsigned (*caps)(unsigned *, unsigned) = (void *)GetProcAddress(h, "WxeVenusCaps");
    instance_fn call = (void *)GetProcAddress(h, "WxeVenusInstance");
    unsigned data[64] = {0};
    if (!caps || !call || caps(data, sizeof(data)) < 156 || !data[4] || !data[38]) {
        FreeLibrary(h);
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    struct wxe_renderer *w = vk_zalloc(a, sizeof(*w), 8, VK_SYSTEM_ALLOCATION_SCOPE_INSTANCE);
    if (!w) {
        FreeLibrary(h);
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    }
    w->call = call;
    w->context = call(0, 0, 0, 0, WXE_VN_OPEN);
    if (!w->context) {
        vk_free(a, w);
        FreeLibrary(h);
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    w->user32 = h;
    struct vn_renderer *r = &w->base;
    r->info.wire_format_version = data[0];
    r->info.vk_xml_version = data[1];
    r->info.vk_ext_command_serialization_spec_version = data[2];
    r->info.vk_mesa_venus_protocol_spec_version = data[3];
    memcpy(r->info.vk_extension_mask, data + 5, 128);
    // The graphics service shares no memory between programs. The kernel marks
    // its instances with the highest bit.
    r->info.has_dma_buf_import = !(w->context >> 31) &&
        GetProcAddress(h, "WxeVenusExport") && GetProcAddress(h, "WxeVenusImport");
    r->info.has_win32_binary = GetProcAddress(h, "WxeVenusSemaphore") != NULL;
    r->info.max_timeline_count = 64;
    r->ops.destroy = wxe_destroy;
    r->ops.submit = wxe_submit;
    r->bo_ops.create_from_device_memory = wxe_bo_create;
    r->bo_ops.destroy = wxe_bo_destroy;
    r->bo_ops.map = wxe_bo_map;
    r->bo_ops.flush = wxe_coherent_barrier;
    r->bo_ops.invalidate = wxe_coherent_barrier;
    r->ops.wait = wxe_wait;
    r->sync_ops.create = wxe_sync_create;
    vn_renderer_shmem_cache_init(&w->cache, r, wxe_discard);
    r->shmem_ops.create = wxe_create;
    r->shmem_ops.destroy = wxe_free;
    *out = r;
    return VK_SUCCESS;
}
