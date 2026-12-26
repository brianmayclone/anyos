// SPDX-License-Identifier: MIT
#include "vn_instance.h"
#include "vn_renderer.h"
#include "vn_renderer_internal.h"
#include "vk_alloc.h"
// The renderer token is scoped to the calling address space. Each instance
// needs its own host Venus namespace even when both use the same GPU.
#include <unistd.h>
#include <stdatomic.h>

// A program with a driver of its own for the processor defines this and gets
// nothing here unless a graphics card does the work.
#ifdef ANYOS_ONLY_A_CARD
enum { LXE_VN_WANTED = 1 };
#else
enum { LXE_VN_WANTED = 0 };
#endif

enum { LXE_VN_OPEN, LXE_VN_CLOSE, LXE_VN_MAP, LXE_VN_CONTROL, LXE_VN_MEMORY, LXE_VN_CAPS = 7, LXE_VN_FREE };
static uintptr_t lxe_call(uintptr_t a, uintptr_t b, uintptr_t c, unsigned context, unsigned op) {
    long result = syscall(0x4159564eL, a, b, c, (unsigned long)context, (unsigned long)op, 0UL);
    return result == -1 ? 0 : (uintptr_t)result;
}

struct lxe_renderer {
    struct vn_renderer base;
    struct vn_renderer_shmem_cache cache;
    unsigned context;
};

// Reuse command and reply
// storage only after the last in-flight Venus reference has been dropped.
// Device-memory objects and shared handles never enter this renderer cache.
static struct vn_renderer_shmem *lxe_create(struct vn_renderer *r, size_t size) {
    if (!size || size > 4194304)
        return NULL;
    struct lxe_renderer *w = (struct lxe_renderer *)r;
    struct vn_renderer_shmem *m = vn_renderer_shmem_cache_get(&w->cache, size);
    if (m) {
        m->refcount = VN_REFCOUNT_INIT(1);
        return m;
    }
    m = calloc(1, sizeof(*m));
    if (!m)
        return NULL;
    m->mmap_ptr = (void *)lxe_call(size, (uintptr_t)&m->res_id, 0, w->context, LXE_VN_MAP);
    if (!m->mmap_ptr) {
        free(m);
        return NULL;
    }
    m->mmap_size = size;
    m->refcount = VN_REFCOUNT_INIT(1);
    return m;
}
// If the kernel refuses this, the mapping stays until the program ends.
static void lxe_give_back(struct vn_renderer *r, void *at, unsigned resource) {
    lxe_call((uintptr_t)at, resource, 0, ((struct lxe_renderer *)r)->context, LXE_VN_FREE);
}
static void lxe_discard(struct vn_renderer *r, struct vn_renderer_shmem *m) {
    lxe_give_back(r, m->mmap_ptr, m->res_id);
    free(m);
}
static void lxe_free(struct vn_renderer *r, struct vn_renderer_shmem *m) {
    if (!vn_renderer_shmem_cache_add(&((struct lxe_renderer *)r)->cache, m))
        lxe_discard(r, m);
}
static VkResult lxe_bo_create(struct vn_renderer *r, VkDeviceSize size, vn_object_id id,
                              VkMemoryPropertyFlags flags, VkExternalMemoryHandleTypeFlags handles,
                              struct vn_renderer_bo **out) {
    const bool mapped = flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT;
    if (!id || (!mapped || handles) ||
        (mapped && !(flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT)) || !size ||
        size > (256u << 20))
        return VK_ERROR_MEMORY_MAP_FAILED;
    struct vn_renderer_bo *bo = calloc(1, sizeof(*bo));
    if (!bo)
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    bo->refcount = VN_REFCOUNT_INIT(1);
    bo->mmap_size = size;
    struct lxe_renderer *w = (struct lxe_renderer *)r;
    bo->mmap_ptr = (void *)lxe_call(size, (uintptr_t)&bo->res_id, id, w->context, LXE_VN_MEMORY);
    if (!bo->res_id || !bo->mmap_ptr) {
        free(bo);
        return VK_ERROR_MEMORY_MAP_FAILED;
    }
    *out = bo;
    return VK_SUCCESS;
}
static bool lxe_bo_destroy(struct vn_renderer *r, struct vn_renderer_bo *bo) {
    lxe_give_back(r, bo->mmap_ptr, bo->res_id);
    free(bo);
    return true;
}
static void *lxe_bo_map(struct vn_renderer *r, struct vn_renderer_bo *bo) { return bo->mmap_ptr; }
static void lxe_coherent_barrier(struct vn_renderer *r, struct vn_renderer_bo *bo,
                                 VkDeviceSize offset, VkDeviceSize size) {
    atomic_thread_fence(memory_order_seq_cst);
}
/* Control calls return when they are done. So a sync only notes in its number
 * that the submission it belongs to went well. Nothing else can use one. */
static VkResult lxe_wait(struct vn_renderer *r, const struct vn_renderer_wait *w) {
    for (unsigned i = 0; i < w->sync_count; i++)
        if (!w->syncs[i]->sync_id)
            return VK_ERROR_DEVICE_LOST;
    return VK_SUCCESS;
}
static VkResult lxe_sync_create(struct vn_renderer *r, uint64_t initial, uint32_t flags,
                                struct vn_renderer_sync **out) {
    if (initial || flags != VN_RENDERER_SYNC_BINARY)
        return VK_ERROR_FEATURE_NOT_PRESENT;
    *out = calloc(1, sizeof(**out));
    return *out ? VK_SUCCESS : VK_ERROR_OUT_OF_HOST_MEMORY;
}
static void lxe_sync_destroy(struct vn_renderer *r, struct vn_renderer_sync *sync) { free(sync); }
static void lxe_destroy(struct vn_renderer *r, const VkAllocationCallbacks *a) {
    vn_renderer_shmem_cache_fini(&((struct lxe_renderer *)r)->cache);
    struct lxe_renderer *w = (struct lxe_renderer *)r;
    lxe_call(0, 0, 0, w->context, LXE_VN_CLOSE);
    vk_free(a, r);
}
static VkResult lxe_submit(struct vn_renderer *r, const struct vn_renderer_submit *s) {
    struct lxe_renderer *w = (struct lxe_renderer *)r;
    for (unsigned i = 0; i < s->batch_count; i++) {
        const struct vn_renderer_submit_batch *b = s->batches + i;
        if (b->ring_idx || b->cs_size > 140 ||
            !lxe_call((uintptr_t)b->cs_data, b->cs_size, 0, w->context, LXE_VN_CONTROL))
            return VK_ERROR_DEVICE_LOST;
        for (unsigned j = 0; j < b->sync_count; j++)
            b->syncs[j]->sync_id = 1;
    }
    return VK_SUCCESS;
}
VkResult vn_renderer_create_virtgpu(struct vn_instance *i, const VkAllocationCallbacks *a,
                                    struct vn_renderer **out) {
    unsigned data[64] = {0};
    if (lxe_call((uintptr_t)data, sizeof(data), LXE_VN_WANTED, 0, LXE_VN_CAPS) < 156 || !data[4] || !data[38])
        return VK_ERROR_INITIALIZATION_FAILED;
    struct lxe_renderer *w = vk_zalloc(a, sizeof(*w), 8, VK_SYSTEM_ALLOCATION_SCOPE_INSTANCE);
    if (!w)
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    w->context = lxe_call(0, 0, 0, 0, LXE_VN_OPEN);
    if (!w->context) {
        vk_free(a, w);
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    struct vn_renderer *r = &w->base;
    r->info.wire_format_version = data[0];
    r->info.vk_xml_version = data[1];
    r->info.vk_ext_command_serialization_spec_version = data[2];
    r->info.vk_mesa_venus_protocol_spec_version = data[3];
    memcpy(r->info.vk_extension_mask, data + 5, 128);
    r->info.max_timeline_count = 64;
#ifdef VN_RENDERER_WAKES
    r->info.wakes = data[40] == 1;
#endif
    r->ops.destroy = lxe_destroy;
    r->ops.submit = lxe_submit;
    r->bo_ops.create_from_device_memory = lxe_bo_create;
    r->bo_ops.destroy = lxe_bo_destroy;
    r->bo_ops.map = lxe_bo_map;
    r->bo_ops.flush = lxe_coherent_barrier;
    r->bo_ops.invalidate = lxe_coherent_barrier;
    r->ops.wait = lxe_wait;
    r->sync_ops.create = lxe_sync_create;
    r->sync_ops.destroy = lxe_sync_destroy;
    vn_renderer_shmem_cache_init(&w->cache, r, lxe_discard);
    r->shmem_ops.create = lxe_create;
    r->shmem_ops.destroy = lxe_free;
    *out = r;
    return VK_SUCCESS;
}
