// SPDX-License-Identifier: MIT
// Opt-in LXE Linux x86-64 ICD. Experimental compute subset, not a conformant
// general Vulkan device. One synchronous queue, one storage buffer per dispatch.
// compute.h is the only backend boundary. Never execute a shader in this ICD.
#define _POSIX_C_SOURCE 200809L
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <vulkan/vulkan.h>
#include <vulkan/vk_icd.h>
#include "compute.h"

#define EXPORT __attribute__((visibility("default")))
#define UNUSED __attribute__((unused))
#define ALLOCATOR const VkAllocationCallbacks *allocator UNUSED
#define DEVICE VkDevice device UNUSED
#define PHYSICAL VkPhysicalDevice physical UNUSED
#define UNSUPPORTED VK_ERROR_FEATURE_NOT_PRESENT
#define INVALID VK_ERROR_INITIALIZATION_FAILED
#define OOM VK_ERROR_OUT_OF_HOST_MEMORY
#define MAX_BYTES (16u * 1024u * 1024u)
#define MAX_GROUPS 65535u
#define MAX_SETS 4096u

// The loader replaces the magic in each dispatchable handle with its own
// dispatch table. Keep that first word intact after handing the object over.
struct VkPhysicalDevice_T {
    VK_LOADER_DATA loader;
    struct anyos_vk_adapter adapter;
};
struct VkInstance_T {
    VK_LOADER_DATA loader;
    struct VkPhysicalDevice_T physical;
    bool available;
};
struct VkQueue_T { VK_LOADER_DATA loader; VkDevice device; };
struct VkDevice_T {
    VK_LOADER_DATA loader;
    struct VkQueue_T queue;
    atomic_uint allocated;
    atomic_bool lost;
};
struct VkFence_T { atomic_bool signaled; };
struct VkDeviceMemory_T {
    unsigned char *data;
    VkDeviceSize size, mapped_start, mapped_end;
};
struct VkBuffer_T {
    VkBufferUsageFlags usage;
    VkDeviceSize size, offset;
    VkDeviceMemory memory;
};
struct VkDescriptorSetLayout_T { char storage; };
struct VkPipelineLayout_T { uint32_t push_mask; };
struct VkDescriptorSet_T {
    VkDescriptorSet next;
    VkDescriptorBufferInfo range;
};
struct VkDescriptorPool_T {
    VkDescriptorSet sets;
    uint32_t capacity, used;
    bool allow_free;
};
struct VkShaderModule_T { struct anyos_vk_module module; };
struct VkPipeline_T {
    struct anyos_vk_program program;
    struct anyos_vk_push push;
    uint32_t layout_mask;
};

struct dispatch {
    VkPipeline pipeline;
    VkDescriptorSet set;
    uint32_t groups;
    uint32_t prepared; // 1-based index, zero uses the immutable pipeline program
};
struct command {
    enum { DISPATCH, COPY, FILL, UPDATE } kind;
    union {
        struct dispatch dispatch;
        struct {
            unsigned char *dst;
            size_t bytes;
            union { unsigned char *src; uint32_t pattern; };
        } transfer;
    };
};
struct VkCommandPool_T {
    VkCommandBuffer head;
    bool allow_reset;
};
struct VkCommandBuffer_T {
    VK_LOADER_DATA loader;
    VkCommandBuffer next;
    VkCommandPool pool;
    enum { INITIAL, RECORDING, EXECUTABLE, CONSUMED } state;
    VkResult error;
    bool one_time;
    struct dispatch current;
    uint32_t set_layout, values[ANYOS_VK_PUSH_WORDS], origins[ANYOS_VK_PUSH_WORDS];
    VkPipeline cached;
    struct anyos_vk_program *prepared;
    uint32_t prepared_count, prepared_capacity;
    struct command *commands;
    size_t count, capacity;
};

VkResult vkEnumerateInstanceVersion(uint32_t *version) {
    *version = VK_API_VERSION_1_0;
    return VK_SUCCESS;
}

VkResult vkEnumerateInstanceExtensionProperties(const char *layer, uint32_t *count,
                                               VkExtensionProperties *props UNUSED) {
    *count = 0;
    return layer ? VK_ERROR_LAYER_NOT_PRESENT : VK_SUCCESS;
}

VkResult vkCreateInstance(const VkInstanceCreateInfo *info, ALLOCATOR, VkInstance *out) {
    if (info->enabledExtensionCount) return VK_ERROR_EXTENSION_NOT_PRESENT;
    VkInstance instance = calloc(1, sizeof(*instance));
    if (!instance) return OOM;
    set_loader_magic_value(instance);
    set_loader_magic_value(&instance->physical);
    instance->available = anyos_vk_available(&instance->physical.adapter) == 1;
    *out = instance;
    return VK_SUCCESS;
}

void vkDestroyInstance(VkInstance instance, ALLOCATOR) { free(instance); }

VkResult vkEnumeratePhysicalDevices(VkInstance instance, uint32_t *count, VkPhysicalDevice *out) {
    if (!instance->available) {
        *count = 0;
        return VK_SUCCESS;
    }
    if (out && !*count) return VK_INCOMPLETE;
    *count = 1;
    if (out) out[0] = &instance->physical;
    return VK_SUCCESS;
}

VkResult vkEnumerateDeviceExtensionProperties(PHYSICAL, const char *layer, uint32_t *count,
                                             VkExtensionProperties *out) {
    return vkEnumerateInstanceExtensionProperties(layer, count, out);
}

VkResult vkEnumerateDeviceLayerProperties(PHYSICAL, uint32_t *count, VkLayerProperties *out UNUSED) {
    *count = 0;
    return VK_SUCCESS;
}

void vkGetPhysicalDeviceProperties(PHYSICAL, VkPhysicalDeviceProperties *out) {
    *out = (VkPhysicalDeviceProperties){
        .apiVersion = VK_API_VERSION_1_0,
        .vendorID = physical->adapter.vendor,
        .deviceID = physical->adapter.device,
        .deviceType = physical->adapter.is_virtual ? VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU
                                                    : VK_PHYSICAL_DEVICE_TYPE_OTHER,
        .deviceName = "anyOS Compute (experimental)",
        .limits = {
            .maxPushConstantsSize = 4 * ANYOS_VK_PUSH_WORDS,
            .maxStorageBufferRange = MAX_BYTES, .maxMemoryAllocationCount = MAX_BYTES,
            .bufferImageGranularity = 1, .maxBoundDescriptorSets = 1,
            .maxPerStageDescriptorStorageBuffers = 1, .maxPerStageResources = 1,
            .maxDescriptorSetStorageBuffers = 1, .maxComputeWorkGroupCount = {MAX_GROUPS, 1, 1},
            .maxComputeWorkGroupInvocations = 256, .maxComputeWorkGroupSize = {256, 1, 1},
            .minMemoryMapAlignment = 64, .minStorageBufferOffsetAlignment = 4,
            .nonCoherentAtomSize = 1,
        },
    };
}

void vkGetPhysicalDeviceFeatures(PHYSICAL, VkPhysicalDeviceFeatures *out) {
    *out = (VkPhysicalDeviceFeatures){0};
}

void vkGetPhysicalDeviceQueueFamilyProperties(PHYSICAL, uint32_t *count, VkQueueFamilyProperties *out) {
    if (out && !*count) return;
    *count = 1;
    if (out) *out = (VkQueueFamilyProperties){ .queueFlags = VK_QUEUE_COMPUTE_BIT, .queueCount = 1 };
}

void vkGetPhysicalDeviceMemoryProperties(PHYSICAL, VkPhysicalDeviceMemoryProperties *out) {
    *out = (VkPhysicalDeviceMemoryProperties){
        .memoryTypeCount = 1, .memoryHeapCount = 1,
        .memoryTypes = {{ .propertyFlags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                         VK_MEMORY_PROPERTY_HOST_COHERENT_BIT | VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT }},
        .memoryHeaps = {{ .size = MAX_BYTES, .flags = VK_MEMORY_HEAP_DEVICE_LOCAL_BIT }},
    };
}

void vkGetPhysicalDeviceFormatProperties(PHYSICAL, VkFormat format UNUSED, VkFormatProperties *out) {
    *out = (VkFormatProperties){0};
}

VkResult vkGetPhysicalDeviceImageFormatProperties(PHYSICAL, VkFormat format UNUSED,
        VkImageType type UNUSED, VkImageTiling tiling UNUSED, VkImageUsageFlags usage UNUSED,
        VkImageCreateFlags flags UNUSED, VkImageFormatProperties *out) {
    *out = (VkImageFormatProperties){0};
    return VK_ERROR_FORMAT_NOT_SUPPORTED;
}

void vkGetPhysicalDeviceSparseImageFormatProperties(PHYSICAL, VkFormat format UNUSED,
        VkImageType type UNUSED, VkSampleCountFlagBits samples UNUSED, VkImageUsageFlags usage UNUSED,
        VkImageTiling tiling UNUSED, uint32_t *count, VkSparseImageFormatProperties *out UNUSED) {
    *count = 0;
}

VkResult vkCreateDevice(PHYSICAL, const VkDeviceCreateInfo *info, ALLOCATOR, VkDevice *out) {
    if (info->enabledExtensionCount) return VK_ERROR_EXTENSION_NOT_PRESENT;
    const VkDeviceQueueCreateInfo *q = info->pQueueCreateInfos;
    if (info->flags || info->queueCreateInfoCount != 1 || !q || q->queueCount != 1 ||
        q->flags || q->queueFamilyIndex) return UNSUPPORTED;
    const VkPhysicalDeviceFeatures none = {0};
    if (info->pEnabledFeatures && memcmp(info->pEnabledFeatures, &none, sizeof(none)))
        return UNSUPPORTED;
    for (const VkBaseInStructure *p = info->pNext; p; p = p->pNext) {
        if (p->sType == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2) {
            const VkPhysicalDeviceFeatures2 *f = (const VkPhysicalDeviceFeatures2 *)p;
            if (memcmp(&f->features, &none, sizeof(none))) return UNSUPPORTED;
        } else if (p->sType != VK_STRUCTURE_TYPE_LOADER_DEVICE_CREATE_INFO) return UNSUPPORTED;
    }
    VkDevice dev = calloc(1, sizeof(*dev));
    if (!dev) return OOM;
    set_loader_magic_value(dev);
    set_loader_magic_value(&dev->queue);
    dev->queue.device = dev;
    atomic_init(&dev->allocated, 0);
    atomic_init(&dev->lost, false);
    *out = dev;
    return VK_SUCCESS;
}

void vkDestroyDevice(VkDevice device, ALLOCATOR) { free(device); }

void vkGetDeviceQueue(VkDevice device, uint32_t family, uint32_t index, VkQueue *out) {
    *out = family || index ? VK_NULL_HANDLE : &device->queue;
}

VkResult vkDeviceWaitIdle(VkDevice device) {
    return atomic_load(&device->lost) ? VK_ERROR_DEVICE_LOST : VK_SUCCESS;
}

VkResult vkQueueWaitIdle(VkQueue queue) { return vkDeviceWaitIdle(queue->device); }

// Resolve whole-size ranges without ever adding an unchecked device offset.
static bool range_size(VkDeviceSize total, VkDeviceSize offset, VkDeviceSize *size) {
    if (offset >= total) return false;
    if (*size == VK_WHOLE_SIZE) *size = total - offset;
    return *size && *size <= total - offset;
}

VkResult vkAllocateMemory(VkDevice device, const VkMemoryAllocateInfo *info,
                          ALLOCATOR, VkDeviceMemory *out) {
    if (info->pNext || info->memoryTypeIndex) return UNSUPPORTED;
    VkDeviceSize size = info->allocationSize;
    if (!size || size > MAX_BYTES) return VK_ERROR_OUT_OF_DEVICE_MEMORY;
    unsigned used = atomic_load(&device->allocated);
    do {
        if (size > MAX_BYTES - used) return VK_ERROR_OUT_OF_DEVICE_MEMORY;
    } while (!atomic_compare_exchange_weak(&device->allocated, &used, used + size));
    VkDeviceMemory m = calloc(1, sizeof(*m));
    void *data;
    if (!m || posix_memalign(&data, 64, size)) {
        atomic_fetch_sub(&device->allocated, size);
        free(m);
        return OOM;
    }
    m->data = data;
    m->size = size;
    *out = m;
    return VK_SUCCESS;
}

void vkFreeMemory(VkDevice device, VkDeviceMemory m, ALLOCATOR) {
    if (m) {
        atomic_fetch_sub(&device->allocated, m->size);
        free(m->data);
        free(m);
    }
}

VkResult vkMapMemory(DEVICE, VkDeviceMemory m, VkDeviceSize offset, VkDeviceSize size,
                     VkMemoryMapFlags flags, void **data) {
    if (!m || flags || m->mapped_end || !range_size(m->size, offset, &size))
        return VK_ERROR_MEMORY_MAP_FAILED;
    m->mapped_start = offset;
    m->mapped_end = offset + size;
    *data = m->data + offset;
    return VK_SUCCESS;
}

void vkUnmapMemory(DEVICE, VkDeviceMemory m) { m->mapped_end = 0; }

VkResult vkFlushMappedMemoryRanges(DEVICE, uint32_t count, const VkMappedMemoryRange *ranges) {
    for (uint32_t i = 0; i < count; ++i) {
        VkDeviceMemory m = ranges[i].memory;
        VkDeviceSize offset = ranges[i].offset, size = ranges[i].size;
        if (!m || offset < m->mapped_start || !range_size(m->mapped_end, offset, &size))
            return VK_ERROR_MEMORY_MAP_FAILED;
    }
    return VK_SUCCESS; // The backend always receives the coherent allocation.
}

VkResult vkInvalidateMappedMemoryRanges(VkDevice device, uint32_t n, const VkMappedMemoryRange *r) {
    return vkFlushMappedMemoryRanges(device, n, r);
}

VkResult vkCreateBuffer(DEVICE, const VkBufferCreateInfo *info, ALLOCATOR, VkBuffer *out) {
    if (info->flags || info->pNext || !info->size || info->size > MAX_BYTES ||
        !info->usage || (info->usage & ~(VK_BUFFER_USAGE_STORAGE_BUFFER_BIT |
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT)) ||
        info->sharingMode != VK_SHARING_MODE_EXCLUSIVE) return UNSUPPORTED;
    *out = calloc(1, sizeof(**out));
    if (!*out) return OOM;
    (*out)->size = info->size;
    (*out)->usage = info->usage;
    return VK_SUCCESS;
}

void vkDestroyBuffer(DEVICE, VkBuffer buffer, ALLOCATOR) { free(buffer); }

void vkGetBufferMemoryRequirements(DEVICE, VkBuffer buffer, VkMemoryRequirements *out) {
    *out = (VkMemoryRequirements){ .size = buffer->size, .alignment = 4, .memoryTypeBits = 1 };
}

VkResult vkBindBufferMemory(DEVICE, VkBuffer buffer, VkDeviceMemory memory, VkDeviceSize offset) {
    if (!buffer || buffer->memory || !memory || (offset & 3) || offset > memory->size ||
        buffer->size > memory->size - offset) return INVALID;
    buffer->offset = offset;
    buffer->memory = memory;
    return VK_SUCCESS;
}

// Every accepted descriptor layout is identical. Pipelines need no reference
// to their source layouts after creation.
VkResult vkCreateDescriptorSetLayout(DEVICE, const VkDescriptorSetLayoutCreateInfo *info,
                                     ALLOCATOR, VkDescriptorSetLayout *out) {
    const VkDescriptorSetLayoutBinding *b = info->pBindings;
    if (info->flags || info->pNext || info->bindingCount != 1 || !b ||
        b->binding || b->descriptorType != VK_DESCRIPTOR_TYPE_STORAGE_BUFFER ||
        b->descriptorCount != 1 || !(b->stageFlags & VK_SHADER_STAGE_COMPUTE_BIT))
        return UNSUPPORTED;
    *out = calloc(1, sizeof(**out));
    return *out ? VK_SUCCESS : OOM;
}

void vkDestroyDescriptorSetLayout(DEVICE, VkDescriptorSetLayout layout, ALLOCATOR) { free(layout); }

static uint32_t push_mask(VkShaderStageFlags stages, uint32_t offset, uint32_t size) {
    const unsigned limit = 4 * ANYOS_VK_PUSH_WORDS;
    if (stages != VK_SHADER_STAGE_COMPUTE_BIT || !size || ((offset | size) & 3) ||
        offset >= limit || size > limit - offset) return 0;
    return (UINT32_MAX >> (32 - size / 4)) << (offset / 4);
}

VkResult vkCreatePipelineLayout(DEVICE, const VkPipelineLayoutCreateInfo *info,
                                ALLOCATOR, VkPipelineLayout *out) {
    if (info->flags || info->pNext || info->setLayoutCount != 1 ||
        !info->pSetLayouts || !info->pSetLayouts[0] || info->pushConstantRangeCount > 1)
        return UNSUPPORTED;
    uint32_t mask = 0;
    if (info->pushConstantRangeCount) {
        const VkPushConstantRange *r = info->pPushConstantRanges;
        if (!r || !(mask = push_mask(r->stageFlags, r->offset, r->size))) return UNSUPPORTED;
    }
    *out = malloc(sizeof(**out));
    if (!*out) return OOM;
    (*out)->push_mask = mask;
    return VK_SUCCESS;
}

void vkDestroyPipelineLayout(DEVICE, VkPipelineLayout layout, ALLOCATOR) { free(layout); }

VkResult vkCreateDescriptorPool(DEVICE, const VkDescriptorPoolCreateInfo *info,
                                ALLOCATOR, VkDescriptorPool *out) {
    if ((info->flags & ~VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT) ||
        info->pNext || !info->maxSets || info->maxSets > MAX_SETS) return UNSUPPORTED;
    uint64_t buffers = 0;
    for (uint32_t i = 0; i < info->poolSizeCount; ++i) {
        if (info->pPoolSizes[i].type != VK_DESCRIPTOR_TYPE_STORAGE_BUFFER) return UNSUPPORTED;
        buffers += info->pPoolSizes[i].descriptorCount;
    }
    *out = calloc(1, sizeof(**out));
    if (!*out) return OOM;
    (*out)->capacity = buffers < info->maxSets ? buffers : info->maxSets;
    (*out)->allow_free = info->flags & VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT;
    return VK_SUCCESS;
}

static void release_sets(VkDescriptorPool pool, VkDescriptorSet stop) {
    while (pool->sets != stop) {
        VkDescriptorSet set = pool->sets;
        pool->sets = set->next;
        --pool->used;
        free(set);
    }
}

VkResult vkResetDescriptorPool(DEVICE, VkDescriptorPool pool, VkDescriptorPoolResetFlags flags) {
    if (flags) return UNSUPPORTED;
    release_sets(pool, NULL);
    return VK_SUCCESS;
}

void vkDestroyDescriptorPool(DEVICE, VkDescriptorPool pool, ALLOCATOR) {
    if (pool) release_sets(pool, NULL);
    free(pool);
}

VkResult vkAllocateDescriptorSets(DEVICE, const VkDescriptorSetAllocateInfo *info,
                                  VkDescriptorSet *out) {
    VkDescriptorPool pool = info->descriptorPool;
    uint32_t count = info->descriptorSetCount;
    if (!pool || info->pNext || !info->pSetLayouts) return UNSUPPORTED;
    if (count > pool->capacity - pool->used) return VK_ERROR_OUT_OF_POOL_MEMORY;
    VkDescriptorSet stop = pool->sets;
    for (uint32_t i = 0; i < count; ++i) {
        VkDescriptorSet set = info->pSetLayouts[i] ? calloc(1, sizeof(*set)) : NULL;
        if (!set) {
            release_sets(pool, stop);
            memset(out, 0, count * sizeof(*out));
            return info->pSetLayouts[i] ? OOM : INVALID;
        }
        set->next = pool->sets;
        pool->sets = out[i] = set;
        ++pool->used;
    }
    return VK_SUCCESS;
}

VkResult vkFreeDescriptorSets(DEVICE, VkDescriptorPool pool, uint32_t count,
                              const VkDescriptorSet *sets) {
    if (!pool->allow_free) return UNSUPPORTED;
    for (uint32_t i = 0; i < count; ++i) {
        if (!sets[i]) continue;
        VkDescriptorSet *slot = &pool->sets;
        while (*slot && *slot != sets[i]) slot = &(*slot)->next;
        if (!*slot) return INVALID;
        *slot = sets[i]->next;
        free(sets[i]);
        --pool->used;
    }
    return VK_SUCCESS;
}

void vkUpdateDescriptorSets(DEVICE, uint32_t write_count, const VkWriteDescriptorSet *writes,
                            uint32_t copy_count, const VkCopyDescriptorSet *copies) {
    // Vulkan has no VkResult for updates. Clear invalid bindings so submission
    // fails instead of executing against a stale range.
    for (uint32_t i = 0; i < write_count; ++i) {
        const VkWriteDescriptorSet *w = &writes[i];
        if (!w->dstSet) continue;
        bool valid = !w->dstBinding && !w->dstArrayElement && w->descriptorCount == 1 &&
                     w->descriptorType == VK_DESCRIPTOR_TYPE_STORAGE_BUFFER && w->pBufferInfo;
        w->dstSet->range = valid ? *w->pBufferInfo : (VkDescriptorBufferInfo){0};
    }
    for (uint32_t i = 0; i < copy_count; ++i) {
        const VkCopyDescriptorSet *c = &copies[i];
        if (!c->dstSet) continue;
        bool valid = !c->dstBinding && !c->dstArrayElement && !c->srcBinding &&
                     !c->srcArrayElement && c->descriptorCount == 1 && c->srcSet;
        c->dstSet->range = valid ? c->srcSet->range : (VkDescriptorBufferInfo){0};
    }
}

VkResult vkCreateShaderModule(DEVICE, const VkShaderModuleCreateInfo *info,
                              ALLOCATOR, VkShaderModule *out) {
    size_t bytes = info->codeSize;
    if (info->flags || info->pNext || !info->pCode || bytes < 20 || bytes > 65536 ||
        (bytes & 3) || info->pCode[0] != 0x07230203) return UNSUPPORTED;
    VkShaderModule shader = malloc(sizeof(*shader));
    if (!shader) return OOM;
    if (!anyos_vk_compile(&shader->module, info->pCode, bytes)) {
        free(shader);
        return UNSUPPORTED;
    }
    *out = shader;
    return VK_SUCCESS;
}

void vkDestroyShaderModule(DEVICE, VkShaderModule module, ALLOCATOR) { free(module); }

// SPIR-V has already been lowered. Apply only used SpecIds, keeping each
// module's defaults intact for other pipelines. Map offsets may be unaligned.
static bool specialize(VkPipeline pipeline, const struct anyos_vk_module *module,
                       const VkSpecializationInfo *info) {
    if (!info || !info->mapEntryCount) return true;
    if (!info->pMapEntries || !info->pData) return false;
    uint32_t applied = 0;
    for (uint32_t i = 0; i < info->mapEntryCount; ++i) {
        const VkSpecializationMapEntry *e = &info->pMapEntries[i];
        if (e->offset >= info->dataSize || e->size > info->dataSize - e->offset) return false;
        for (unsigned j = 0; j < module->spec_count; ++j) {
            if (e->constantID != module->specs[j].id) continue;
            if (e->size != 4 || (applied & (1u << j))) return false;
            applied |= 1u << j;
            memcpy(&pipeline->program.words[module->specs[j].word],
                   (const unsigned char *)info->pData + e->offset, 4);
        }
    }
    return true;
}

VkResult vkCreateComputePipelines(DEVICE, VkPipelineCache cache, uint32_t count,
        const VkComputePipelineCreateInfo *infos, ALLOCATOR, VkPipeline *out) {
    memset(out, 0, count * sizeof(*out));
    if (cache) return UNSUPPORTED;
    VkResult status = VK_SUCCESS;
    for (uint32_t i = 0; i < count; ++i) {
        const VkComputePipelineCreateInfo *info = &infos[i];
        const VkPipelineShaderStageCreateInfo *stage = &info->stage;
        VkShaderModule shader = stage->module;
        if (info->pNext || !info->layout ||
            (info->flags & ~VK_PIPELINE_CREATE_DISABLE_OPTIMIZATION_BIT) ||
            stage->stage != VK_SHADER_STAGE_COMPUTE_BIT || stage->flags || stage->pNext ||
            !shader || !stage->pName || strcmp(stage->pName, "main") ||
            (shader->module.push.mask & ~info->layout->push_mask)) {
            status = UNSUPPORTED;
            continue;
        }
        // The application can destroy its shader module immediately.
        VkPipeline p = malloc(sizeof(*p));
        if (!p) {
            status = OOM;
            continue;
        }
        p->program = shader->module.program;
        p->push = shader->module.push;
        p->layout_mask = info->layout->push_mask;
        if (!specialize(p, &shader->module, stage->pSpecializationInfo)) {
            free(p);
            status = UNSUPPORTED;
            continue;
        }
        out[i] = p;
    }
    return status;
}

void vkDestroyPipeline(DEVICE, VkPipeline pipeline, ALLOCATOR) { free(pipeline); }

VkResult vkCreateCommandPool(DEVICE, const VkCommandPoolCreateInfo *info,
                             ALLOCATOR, VkCommandPool *out) {
    if (info->pNext || info->queueFamilyIndex ||
        (info->flags & ~(VK_COMMAND_POOL_CREATE_TRANSIENT_BIT |
                         VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT))) return UNSUPPORTED;
    *out = calloc(1, sizeof(**out));
    if (!*out) return OOM;
    (*out)->allow_reset = info->flags & VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    return VK_SUCCESS;
}

static void clear_commands(VkCommandBuffer cmd) {
    for (size_t i = 0; i < cmd->count; ++i)
        if (cmd->commands[i].kind == UPDATE) free(cmd->commands[i].transfer.src);
    cmd->count = 0;
}

static void release_commands(VkCommandBuffer cmd) {
    clear_commands(cmd);
    free(cmd->prepared);
    free(cmd->commands);
    free(cmd);
}

static void release_until(VkCommandPool pool, VkCommandBuffer stop) {
    while (pool->head != stop) {
        VkCommandBuffer cmd = pool->head;
        pool->head = cmd->next;
        release_commands(cmd);
    }
}

void vkDestroyCommandPool(DEVICE, VkCommandPool pool, ALLOCATOR) {
    if (pool) release_until(pool, NULL);
    free(pool);
}

VkResult vkAllocateCommandBuffers(DEVICE, const VkCommandBufferAllocateInfo *info,
                                  VkCommandBuffer *out) {
    VkCommandPool pool = info->commandPool;
    if (info->pNext || !pool || info->level != VK_COMMAND_BUFFER_LEVEL_PRIMARY)
        return UNSUPPORTED;
    VkCommandBuffer stop = pool->head;
    for (uint32_t i = 0; i < info->commandBufferCount; ++i) {
        VkCommandBuffer cmd = calloc(1, sizeof(*cmd));
        if (!cmd) {
            release_until(pool, stop);
            memset(out, 0, info->commandBufferCount * sizeof(*out));
            return OOM;
        }
        set_loader_magic_value(cmd);
        cmd->pool = pool;
        cmd->next = pool->head;
        pool->head = out[i] = cmd;
    }
    return VK_SUCCESS;
}

void vkFreeCommandBuffers(DEVICE, VkCommandPool pool, uint32_t count, const VkCommandBuffer *cmds) {
    for (uint32_t i = 0; i < count; ++i) {
        if (!cmds[i]) continue;
        VkCommandBuffer *slot = &pool->head;
        while (*slot && *slot != cmds[i]) slot = &(*slot)->next;
        if (*slot) {
            *slot = cmds[i]->next;
            release_commands(cmds[i]);
        }
    }
}

static void reset_command(VkCommandBuffer cmd, bool release) {
    cmd->current = (struct dispatch){0};
    cmd->cached = NULL;
    cmd->prepared_count = 0;
    memset(cmd->origins, 0, sizeof(cmd->origins));
    cmd->state = INITIAL;
    clear_commands(cmd);
    cmd->error = VK_SUCCESS;
    if (release) {
        free(cmd->prepared);
        cmd->prepared = NULL;
        cmd->prepared_capacity = 0;
        free(cmd->commands);
        cmd->commands = NULL;
        cmd->capacity = 0;
    }
}

VkResult vkResetCommandBuffer(VkCommandBuffer cmd, VkCommandBufferResetFlags flags) {
    if (!cmd->pool->allow_reset || (flags & ~VK_COMMAND_BUFFER_RESET_RELEASE_RESOURCES_BIT))
        return UNSUPPORTED;
    reset_command(cmd, flags & VK_COMMAND_BUFFER_RESET_RELEASE_RESOURCES_BIT);
    return VK_SUCCESS;
}

VkResult vkResetCommandPool(DEVICE, VkCommandPool pool, VkCommandPoolResetFlags flags) {
    if (flags & ~VK_COMMAND_POOL_RESET_RELEASE_RESOURCES_BIT) return UNSUPPORTED;
    for (VkCommandBuffer cmd = pool->head; cmd; cmd = cmd->next)
        reset_command(cmd, flags & VK_COMMAND_POOL_RESET_RELEASE_RESOURCES_BIT);
    return VK_SUCCESS;
}

VkResult vkBeginCommandBuffer(VkCommandBuffer cmd, const VkCommandBufferBeginInfo *begin) {
    if (cmd->state == RECORDING || (cmd->state != INITIAL && !cmd->pool->allow_reset)) return INVALID;
    if (begin->pNext || (begin->flags & ~(VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT |
                                         VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT)))
        return UNSUPPORTED;
    reset_command(cmd, false);
    cmd->state = RECORDING;
    cmd->one_time = begin->flags & VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    return VK_SUCCESS;
}

VkResult vkEndCommandBuffer(VkCommandBuffer cmd) {
    if (cmd->state != RECORDING) return INVALID;
    cmd->state = cmd->error == VK_SUCCESS ? EXECUTABLE : CONSUMED;
    return cmd->error;
}

void vkCmdBindPipeline(VkCommandBuffer cmd, VkPipelineBindPoint point, VkPipeline pipeline) {
    if (point != VK_PIPELINE_BIND_POINT_COMPUTE || !pipeline) cmd->error = UNSUPPORTED;
    else cmd->current.pipeline = pipeline;
}

void vkCmdBindDescriptorSets(VkCommandBuffer cmd, VkPipelineBindPoint point, VkPipelineLayout layout,
                             uint32_t first, uint32_t count, const VkDescriptorSet *sets,
                             uint32_t dynamic_count, const uint32_t *offsets UNUSED) {
    if (point != VK_PIPELINE_BIND_POINT_COMPUTE || !layout || first || count != 1 ||
        !sets || !sets[0] || dynamic_count) cmd->error = UNSUPPORTED;
    else {
        cmd->current.set = sets[0];
        cmd->set_layout = layout->push_mask;
    }
}

void vkCmdPushConstants(VkCommandBuffer cmd, VkPipelineLayout layout, VkShaderStageFlags stages,
                        uint32_t offset, uint32_t size, const void *values) {
    uint32_t mask = push_mask(stages, offset, size);
    if (cmd->state != RECORDING || !layout || !values || !mask || (mask & ~layout->push_mask)) {
        cmd->error = INVALID;
        return;
    }
    uint32_t first = offset / 4;
    memcpy(cmd->values + first, values, size);
    for (uint32_t i = first; i < first + size / 4; ++i)
        cmd->origins[i] = layout->push_mask;
    cmd->cached = NULL;
}

// Patch an immutable program once per changed push state at record time.
// Subsequent dispatches and repeated submissions reuse that same snapshot.
// Use indices because growing the array can move previously recorded grids.
static uint32_t prepare_program(VkCommandBuffer cmd, VkPipeline pipeline) {
    const struct anyos_vk_push *push = &pipeline->push;
    if (!push->count) return 0;
    if (cmd->cached == pipeline) return cmd->prepared_count;
    for (unsigned i = 0; i < push->count; ++i) {
        if (cmd->origins[push->refs[i].slot] != pipeline->layout_mask) {
            cmd->error = INVALID;
            return 0;
        }
    }
    if (cmd->prepared_count == cmd->prepared_capacity) {
        if (cmd->prepared_capacity > UINT32_MAX / 2) {
            cmd->error = OOM;
            return 0;
        }
        uint32_t capacity = cmd->prepared_capacity ? cmd->prepared_capacity * 2 : 4;
        void *larger = realloc(cmd->prepared, capacity * sizeof(*cmd->prepared));
        if (!larger) {
            cmd->error = OOM;
            return 0;
        }
        cmd->prepared = larger;
        cmd->prepared_capacity = capacity;
    }
    struct anyos_vk_program *grid = &cmd->prepared[cmd->prepared_count++];
    *grid = pipeline->program;
    for (unsigned i = 0; i < push->count; ++i)
        grid->words[push->refs[i].word] = cmd->values[push->refs[i].slot];
    cmd->cached = pipeline;
    return cmd->prepared_count;
}

static struct command *append_command(VkCommandBuffer cmd) {
    if (cmd->error) return NULL;
    if (cmd->state != RECORDING) {
        cmd->error = INVALID;
        return NULL;
    }
    if (cmd->count == cmd->capacity) {
        size_t capacity = cmd->capacity ? cmd->capacity * 2 : 8;
        if (capacity > SIZE_MAX / sizeof(*cmd->commands)) {
            cmd->error = OOM;
            return NULL;
        }
        void *larger = realloc(cmd->commands, capacity * sizeof(*cmd->commands));
        if (!larger) {
            cmd->error = OOM;
            return NULL;
        }
        cmd->commands = larger;
        cmd->capacity = capacity;
    }
    return &cmd->commands[cmd->count++];
}

void vkCmdDispatch(VkCommandBuffer cmd, uint32_t x, uint32_t y, uint32_t z) {
    if (cmd->error) return;
    if (cmd->state != RECORDING || !cmd->current.pipeline || !cmd->current.set ||
        cmd->current.pipeline->layout_mask != cmd->set_layout) {
        cmd->error = INVALID;
        return;
    }
    if (!x || !y || !z) return;
    if (x > MAX_GROUPS || y != 1 || z != 1) {
        cmd->error = UNSUPPORTED;
        return;
    }
    cmd->current.prepared = prepare_program(cmd, cmd->current.pipeline);
    struct command *op = append_command(cmd);
    if (!op) return;
    cmd->current.groups = x;
    *op = (struct command){ .kind = DISPATCH, .dispatch = cmd->current };
}

// All buffers are bound once to coherent guest storage. Validate the
// ranges when recording, and move bytes only when this queue executes.
static unsigned char *transfer_range(VkBuffer b, VkBufferUsageFlags use,
                                      VkDeviceSize offset, VkDeviceSize size) {
    if (!b || !b->memory || !(b->usage & use) || !size ||
        offset >= b->size || size > b->size - offset) return NULL;
    return b->memory->data + b->offset + offset;
}

void vkCmdCopyBuffer(VkCommandBuffer cmd, VkBuffer src, VkBuffer dst,
                     uint32_t count, const VkBufferCopy *regions) {
    if (!regions || !count) {
        cmd->error = INVALID;
        return;
    }
    for (uint32_t i = 0; i < count; ++i) {
        const VkBufferCopy *r = &regions[i];
        unsigned char *from = transfer_range(src, VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                                             r->srcOffset, r->size);
        unsigned char *to = transfer_range(dst, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                                           r->dstOffset, r->size);
        if (!from || !to || (src->memory == dst->memory &&
                            from < to + r->size && to < from + r->size)) {
            cmd->error = INVALID;
            return;
        }
        struct command *op = append_command(cmd);
        if (!op) return;
        *op = (struct command){ .kind = COPY,
            .transfer = { .src = from, .dst = to, .bytes = r->size } };
    }
}

void vkCmdFillBuffer(VkCommandBuffer cmd, VkBuffer b, VkDeviceSize offset,
                     VkDeviceSize size, uint32_t pattern) {
    if (size == VK_WHOLE_SIZE && b && offset < b->size)
        size = (b->size - offset) & ~(VkDeviceSize)3;
    unsigned char *to = transfer_range(b, VK_BUFFER_USAGE_TRANSFER_DST_BIT, offset, size);
    if (!to || ((offset | size) & 3)) {
        cmd->error = INVALID;
        return;
    }
    struct command *op = append_command(cmd);
    if (op) *op = (struct command){ .kind = FILL,
        .transfer = { .pattern = pattern, .dst = to, .bytes = size } };
}

void vkCmdUpdateBuffer(VkCommandBuffer cmd, VkBuffer b, VkDeviceSize offset,
                       VkDeviceSize size, const void *src) {
    unsigned char *to = transfer_range(b, VK_BUFFER_USAGE_TRANSFER_DST_BIT, offset, size);
    if (!src || !to || size > 65536 || ((offset | size) & 3)) {
        cmd->error = INVALID;
        return;
    }
    struct command *op = append_command(cmd);
    if (!op) return;
    *op = (struct command){ .kind = UPDATE,
        .transfer = { .src = malloc(size), .dst = to, .bytes = size } };
    if (!op->transfer.src) cmd->error = OOM;
    else memcpy(op->transfer.src, src, size);
}

void vkCmdPipelineBarrier(VkCommandBuffer cmd, VkPipelineStageFlags src UNUSED,
        VkPipelineStageFlags dst UNUSED, VkDependencyFlags flags, uint32_t memory_count UNUSED,
        const VkMemoryBarrier *memory UNUSED, uint32_t buffer_count,
        const VkBufferMemoryBarrier *buffers, uint32_t image_count,
        const VkImageMemoryBarrier *images UNUSED) {
    // Each dispatch completes and writes back its coherent data before the
    // next command starts. There are no images or queue ownership transfers.
    if (flags || image_count) cmd->error = UNSUPPORTED;
    for (uint32_t i = 0; i < buffer_count; ++i)
        if (buffers[i].srcQueueFamilyIndex != buffers[i].dstQueueFamilyIndex)
            cmd->error = UNSUPPORTED;
}

VkResult vkCreateFence(DEVICE, const VkFenceCreateInfo *info, ALLOCATOR, VkFence *out) {
    if (info->pNext || (info->flags & ~VK_FENCE_CREATE_SIGNALED_BIT)) return UNSUPPORTED;
    *out = malloc(sizeof(**out));
    if (!*out) return OOM;
    atomic_init(&(*out)->signaled, !!(info->flags & VK_FENCE_CREATE_SIGNALED_BIT));
    return VK_SUCCESS;
}

void vkDestroyFence(DEVICE, VkFence fence, ALLOCATOR) { free(fence); }

VkResult vkResetFences(DEVICE, uint32_t count, const VkFence *fences) {
    for (uint32_t i = 0; i < count; ++i) atomic_store(&fences[i]->signaled, false);
    return VK_SUCCESS;
}

VkResult vkGetFenceStatus(VkDevice device, VkFence fence) {
    if (atomic_load(&device->lost)) return VK_ERROR_DEVICE_LOST;
    return atomic_load(&fence->signaled) ? VK_SUCCESS : VK_NOT_READY;
}

static uint64_t now_ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) return 0;
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

VkResult vkWaitForFences(VkDevice device, uint32_t count, const VkFence *fences, VkBool32 all, uint64_t timeout) {
    uint64_t start = now_ns();
    for (;;) {
        if (atomic_load(&device->lost)) return VK_ERROR_DEVICE_LOST;
        uint32_t ready = 0;
        for (uint32_t i = 0; i < count; ++i)
            ready += atomic_load(&fences[i]->signaled);
        if (all ? ready == count : ready != 0) return VK_SUCCESS;
        uint64_t elapsed = now_ns() - start;
        if (elapsed >= timeout) return VK_TIMEOUT;
        // A different thread can submit to the queue while this one waits.
        uint64_t remaining = timeout - elapsed;
        struct timespec delay = {0, remaining < 1000000 ? remaining : 1000000};
        nanosleep(&delay, NULL);
    }
}

static bool resolve(const struct dispatch *op, void **data, size_t *bytes) {
    // Resolve descriptors at submit time. Range and binding offset are
    // independent. Neither one can expand a descriptor beyond its buffer.
    VkDescriptorBufferInfo range = op->set->range;
    VkBuffer b = range.buffer;
    if (!b || !b->memory || !(b->usage & VK_BUFFER_USAGE_STORAGE_BUFFER_BIT) ||
        !range_size(b->size, range.offset, &range.range) ||
        ((range.offset | range.range) & 3) ||
        !anyos_vk_fits(&op->pipeline->program, range.range, op->groups)) return false;
    *data = b->memory->data + b->offset + range.offset;
    *bytes = range.range;
    return true;
}

VkResult vkQueueSubmit(VkQueue queue, uint32_t count, const VkSubmitInfo *submits, VkFence fence) {
    if (atomic_load(&queue->device->lost)) return VK_ERROR_DEVICE_LOST;
    // Validate the entire batch before performing the first write.
    void *data;
    size_t bytes;
    for (uint32_t i = 0; i < count; ++i) {
        const VkSubmitInfo *s = &submits[i];
        if (s->pNext || s->waitSemaphoreCount || s->signalSemaphoreCount)
            return UNSUPPORTED;
        for (uint32_t j = 0; j < s->commandBufferCount; ++j) {
            VkCommandBuffer cmd = s->pCommandBuffers[j];
            if (!cmd || cmd->state != EXECUTABLE) return INVALID;
            for (size_t k = 0; k < cmd->count; ++k) {
                const struct command *op = &cmd->commands[k];
                if (op->kind == DISPATCH && !resolve(&op->dispatch, &data, &bytes)) return INVALID;
            }
        }
    }
    for (uint32_t i = 0; i < count; ++i) {
        const VkSubmitInfo *s = &submits[i];
        for (uint32_t j = 0; j < s->commandBufferCount; ++j) {
            VkCommandBuffer cmd = s->pCommandBuffers[j];
            if (cmd->state != EXECUTABLE) return INVALID;
            if (cmd->one_time) cmd->state = CONSUMED;
            for (size_t k = 0; k < cmd->count; ++k) {
                const struct command *record = &cmd->commands[k];
                if (record->kind == FILL) {
                    for (size_t n = 0; n < record->transfer.bytes; n += 4)
                        memcpy(record->transfer.dst + n, &record->transfer.pattern, 4);
                    continue;
                }
                if (record->kind == COPY || record->kind == UPDATE) {
                    memcpy(record->transfer.dst, record->transfer.src, record->transfer.bytes);
                    continue;
                }
                const struct dispatch *op = &record->dispatch;
                const struct anyos_vk_program *program = op->prepared
                    ? &cmd->prepared[op->prepared - 1] : &op->pipeline->program;
                if (!resolve(op, &data, &bytes)) return INVALID;
                if (anyos_vk_dispatch(program, data, bytes, op->groups) != 1) {
                    // A blocked waiter must observe the lost device even
                    // when the failed submission never signals its fence.
                    atomic_store(&queue->device->lost, true);
                    return VK_ERROR_DEVICE_LOST;
                }
            }
        }
    }
    if (fence) atomic_store(&fence->signaled, true);
    return VK_SUCCESS;
}

// Unsupported object types must not yield usable handles. Other unavailable
// entry points are omitted from the ICD dispatch tables.
VkResult vkCreateImage(DEVICE, const VkImageCreateInfo *info UNUSED, ALLOCATOR, VkImage *out) {
    *out = VK_NULL_HANDLE;
    return VK_ERROR_FORMAT_NOT_SUPPORTED;
}

VkResult vkCreateGraphicsPipelines(DEVICE, VkPipelineCache cache UNUSED, uint32_t count,
        const VkGraphicsPipelineCreateInfo *infos UNUSED, ALLOCATOR, VkPipeline *out) {
    memset(out, 0, count * sizeof(*out));
    return UNSUPPORTED;
}

#define NO_CREATE(type) \
    VkResult vkCreate##type(DEVICE, const Vk##type##CreateInfo *info UNUSED, \
                            ALLOCATOR, Vk##type *out) { \
        *out = VK_NULL_HANDLE; \
        return UNSUPPORTED; \
    }

NO_CREATE(Semaphore)
NO_CREATE(Event)
NO_CREATE(QueryPool)
NO_CREATE(BufferView)
NO_CREATE(ImageView)
NO_CREATE(Sampler)
NO_CREATE(RenderPass)
NO_CREATE(Framebuffer)
NO_CREATE(PipelineCache)

#define PROC(fn) if (!strcmp(name, #fn)) return (PFN_vkVoidFunction)fn

PFN_vkVoidFunction vkGetDeviceProcAddr(DEVICE, const char *name) {
    PROC(vkGetDeviceProcAddr);
    PROC(vkDestroyDevice);
    PROC(vkGetDeviceQueue);
    PROC(vkDeviceWaitIdle);
    PROC(vkQueueWaitIdle);
    PROC(vkQueueSubmit);
    PROC(vkAllocateMemory);
    PROC(vkFreeMemory);
    PROC(vkMapMemory);
    PROC(vkUnmapMemory);
    PROC(vkFlushMappedMemoryRanges);
    PROC(vkInvalidateMappedMemoryRanges);
    PROC(vkCreateBuffer);
    PROC(vkDestroyBuffer);
    PROC(vkGetBufferMemoryRequirements);
    PROC(vkBindBufferMemory);
    PROC(vkCreateDescriptorSetLayout);
    PROC(vkDestroyDescriptorSetLayout);
    PROC(vkCreateDescriptorPool);
    PROC(vkDestroyDescriptorPool);
    PROC(vkResetDescriptorPool);
    PROC(vkAllocateDescriptorSets);
    PROC(vkFreeDescriptorSets);
    PROC(vkUpdateDescriptorSets);
    PROC(vkCreateShaderModule);
    PROC(vkDestroyShaderModule);
    PROC(vkCreatePipelineLayout);
    PROC(vkDestroyPipelineLayout);
    PROC(vkCreateComputePipelines);
    PROC(vkDestroyPipeline);
    PROC(vkCreateCommandPool);
    PROC(vkDestroyCommandPool);
    PROC(vkResetCommandPool);
    PROC(vkAllocateCommandBuffers);
    PROC(vkFreeCommandBuffers);
    PROC(vkBeginCommandBuffer);
    PROC(vkResetCommandBuffer);
    PROC(vkEndCommandBuffer);
    PROC(vkCmdBindPipeline);
    PROC(vkCmdBindDescriptorSets);
    PROC(vkCmdPushConstants);
    PROC(vkCmdCopyBuffer);
    PROC(vkCmdFillBuffer);
    PROC(vkCmdUpdateBuffer);
    PROC(vkCmdDispatch);
    PROC(vkCmdPipelineBarrier);
    PROC(vkCreateFence);
    PROC(vkDestroyFence);
    PROC(vkGetFenceStatus);
    PROC(vkResetFences);
    PROC(vkWaitForFences);
    PROC(vkCreateImage);
    PROC(vkCreateGraphicsPipelines);
    PROC(vkCreateSemaphore);
    PROC(vkCreateEvent);
    PROC(vkCreateQueryPool);
    PROC(vkCreateBufferView);
    PROC(vkCreateImageView);
    PROC(vkCreateSampler);
    PROC(vkCreateRenderPass);
    PROC(vkCreateFramebuffer);
    PROC(vkCreatePipelineCache);
    return NULL;
}

EXPORT VkResult vk_icdNegotiateLoaderICDInterfaceVersion(uint32_t *version) {
    if (*version < 4) return VK_ERROR_INCOMPATIBLE_DRIVER;
    if (*version > 5) *version = 5;
    return VK_SUCCESS;
}

EXPORT PFN_vkVoidFunction vk_icdGetPhysicalDeviceProcAddr(VkInstance instance UNUSED,
                                                          const char *name UNUSED) {
    return NULL; // No physical-device extensions.
}

EXPORT PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
    PROC(vk_icdNegotiateLoaderICDInterfaceVersion);
    PROC(vk_icdGetPhysicalDeviceProcAddr);
    PROC(vk_icdGetInstanceProcAddr);
    PROC(vkGetInstanceProcAddr);
    PROC(vkEnumerateInstanceVersion);
    PROC(vkEnumerateInstanceExtensionProperties);
    PROC(vkCreateInstance);
    if (!instance) return NULL;
    PROC(vkDestroyInstance);
    PROC(vkEnumeratePhysicalDevices);
    PROC(vkGetPhysicalDeviceProperties);
    PROC(vkGetPhysicalDeviceFeatures);
    PROC(vkGetPhysicalDeviceQueueFamilyProperties);
    PROC(vkGetPhysicalDeviceMemoryProperties);
    PROC(vkGetPhysicalDeviceFormatProperties);
    PROC(vkGetPhysicalDeviceImageFormatProperties);
    PROC(vkGetPhysicalDeviceSparseImageFormatProperties);
    PROC(vkEnumerateDeviceExtensionProperties);
    PROC(vkEnumerateDeviceLayerProperties);
    PROC(vkCreateDevice);
    return vkGetDeviceProcAddr(NULL, name);
}

PFN_vkVoidFunction vkGetInstanceProcAddr(VkInstance instance, const char *name) {
    return vk_icdGetInstanceProcAddr(instance, name);
}
