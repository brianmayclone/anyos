/* Optional host test transport. No register access, privileged ioctls,
 * custom kernel interfaces, queue takeover or system framebuffer access. */
#include <amdgpu.h>
#include <amdgpu_drm.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

struct buffer {
    amdgpu_bo_handle bo;
    amdgpu_va_handle range;
    uint64_t va, size;
    void *cpu;
    int mapped;
};

struct transport {
    int fd;
    amdgpu_device_handle device;
    amdgpu_context_handle context;
    amdgpu_bo_list_handle resources;
    struct buffer data, ib;
    uint64_t pending;
};

static void release(struct buffer *b) {
    if (b->cpu) amdgpu_bo_cpu_unmap(b->bo);
    if (b->mapped) amdgpu_bo_va_op(b->bo, 0, b->size, b->va, 0, AMDGPU_VA_OP_UNMAP);
    if (b->range) amdgpu_va_range_free(b->range);
    if (b->bo) amdgpu_bo_free(b->bo);
}

void test_release(struct transport *t) {
    /* On timeout the DRM file and its unfinished BOs are retained until
       process exit. The kernel handles lifetime of outstanding requests. */
    if (t->pending) return;
    if (t->resources) amdgpu_bo_list_destroy(t->resources);
    release(&t->ib);
    release(&t->data);
    if (t->context) amdgpu_cs_ctx_free(t->context);
    if (t->device) amdgpu_device_deinitialize(t->device);
    if (t->fd >= 0) close(t->fd);
    free(t);
}

struct transport *test_open(const char *node, uint32_t *fw) {
    uint32_t major, minor, feature;
    struct amdgpu_gpu_info gpu = {0};
    struct drm_amdgpu_info_hw_ip ip = {0};
    struct transport *t = calloc(1, sizeof(*t));
    if (!t) return NULL;
    t->fd = open(node, O_RDWR | O_CLOEXEC | O_NOFOLLOW);
    if (t->fd < 0 ||
        amdgpu_device_initialize(t->fd, &major, &minor, &t->device) ||
        amdgpu_query_gpu_info(t->device, &gpu) || gpu.asic_id != 0x13c0 ||
        amdgpu_query_hw_ip_info(t->device, AMDGPU_HW_IP_VCN_ENC, 0, &ip) ||
        ip.ip_discovery_version != 0x30102 || !(ip.available_rings & 1) ||
        ip.ib_start_alignment != 256 || ip.ib_size_alignment != 4 ||
        amdgpu_query_firmware_version(t->device, AMDGPU_INFO_FW_VCN, 0, 0, fw, &feature) ||
        amdgpu_cs_ctx_create(t->device, &t->context)) {
        test_release(t);
        return NULL;
    }
    printf("AMD %04x VCN %06x firmware %08x\n",gpu.asic_id,ip.ip_discovery_version,*fw);
    fflush(stdout);
    return t;
}

static int allocate(amdgpu_device_handle d, struct buffer *b, uint64_t size, uint64_t access) {
    struct amdgpu_bo_alloc_request r = {
        .alloc_size = size, .phys_alignment = 4096,
        .preferred_heap = AMDGPU_GEM_DOMAIN_GTT,
        .flags = AMDGPU_GEM_CREATE_CPU_ACCESS_REQUIRED
    };
    b->size = size;
    if (amdgpu_bo_alloc(d, &r, &b->bo) ||
        amdgpu_va_range_alloc(d, amdgpu_gpu_va_range_general, size, 4096,
                              0, &b->va, &b->range, 0) ||
        !b->va || b->va % 4096 || b->va > (1ull << 47) - size ||
        amdgpu_bo_va_op(b->bo, 0, size, b->va, access, AMDGPU_VA_OP_MAP))
        return -1;
    b->mapped = 1;
    return amdgpu_bo_cpu_map(b->bo, &b->cpu);
}

void *test_bind(struct transport *t, uint64_t size, uint64_t *base) {
    if (!size || size % 4096 || size > 128*1024*1024 || t->ib.bo || t->data.bo ||
        allocate(t->device, &t->data, size, AMDGPU_VM_PAGE_READABLE | AMDGPU_VM_PAGE_WRITEABLE) ||
        allocate(t->device, &t->ib, 4096, AMDGPU_VM_PAGE_READABLE | AMDGPU_VM_PAGE_EXECUTABLE))
        return NULL;
    amdgpu_bo_handle bos[] = {t->data.bo, t->ib.bo};
    if (amdgpu_bo_list_create(t->device, 2, bos, NULL, &t->resources))
        return NULL;
    *base = t->data.va;
    return t->data.cpu;
}

int test_submit(struct transport *t, const uint32_t *ib, uint32_t count) {
    if (t->pending || !t->resources || count == 0 || count > 384) return -EINVAL;
    memcpy(t->ib.cpu, ib, 4*count);
    struct amdgpu_cs_ib_info cmd = {.ib_mc_address=t->ib.va, .size=count};
    struct amdgpu_cs_request req = {
        .ip_type=AMDGPU_HW_IP_VCN_ENC, .ring=0, .ip_instance=0,
        .resources=t->resources, .number_of_ibs=1, .ibs=&cmd
    };
    int result = amdgpu_cs_submit(t->context, 0, &req, 1);
    if (!result) t->pending = req.seq_no;
    return result;
}

int test_wait(struct transport *t, uint32_t timeout_us) {
    if (!t->pending) return -EINVAL;
    struct amdgpu_cs_fence f = {
        .context=t->context, .ip_type=AMDGPU_HW_IP_VCN_ENC,
        .ip_instance=0, .ring=0, .fence=t->pending
    };
    uint32_t done = 0;
    int result = amdgpu_cs_query_fence_status(&f, 1000ull*timeout_us, 0, &done);
    if (result) return result;
    if (!done) return -ETIMEDOUT;
    t->pending = 0;
    return 0;
}
