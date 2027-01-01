// SPDX-License-Identifier: MIT
// Part of windows_vulkan_as_card.c with -DCARD_KINDS: the processor shows the five kinds
// of memory of a large graphics card. The last one is on the card and the processor sees
// it, so it cannot be made of pages that somebody else brings (#3129).
enum { KINDS = 5, ON_CARD_AND_SEEN = 4 };
static const VkMemoryPropertyFlags kind_flags[KINDS] = { 0, 1, 2 | 4, 2 | 4 | 8, 1 | 2 | 4 };
static const uint32_t kind_heaps[KINDS] = { 1, 0, 1, 1, 0 };
static uint32_t real_kind;

static uint32_t bits_of(uint32_t real_bits) { return real_bits >> real_kind & 1 ? (1u << KINDS) - 1 : 0; }

static void disguise_memory(VkPhysicalDeviceMemoryProperties *p) {
    for (uint32_t i = 0; i < p->memoryTypeCount; ++i)
        if ((p->memoryTypes[i].propertyFlags & 7) == 7) { real_kind = i; break; }
    const VkDeviceSize size = p->memoryHeaps[p->memoryTypes[real_kind].heapIndex].size;
    memset(p, 0, sizeof *p);
    p->memoryTypeCount = KINDS;
    for (int i = 0; i < KINDS; ++i) p->memoryTypes[i] = (VkMemoryType){ kind_flags[i], kind_heaps[i] };
    p->memoryHeapCount = 2;
    p->memoryHeaps[0] = (VkMemoryHeap){ size, VK_MEMORY_HEAP_DEVICE_LOCAL_BIT };
    p->memoryHeaps[1] = (VkMemoryHeap){ size, 0 };
}
static PFN_vkGetPhysicalDeviceMemoryProperties memory_properties;
static VKAPI_ATTR void VKAPI_CALL kinds(VkPhysicalDevice card, VkPhysicalDeviceMemoryProperties *p) {
    memory_properties(card, p);
    disguise_memory(p);
}
static PFN_vkGetPhysicalDeviceMemoryProperties2 memory_properties2;
static VKAPI_ATTR void VKAPI_CALL kinds2(VkPhysicalDevice card, VkPhysicalDeviceMemoryProperties2 *p) {
    memory_properties2(card, p);
    disguise_memory(&p->memoryProperties);
}

static PFN_vkAllocateMemory allocate_kind;
static VKAPI_ATTR VkResult VKAPI_CALL allocate_of_kind(VkDevice device, const VkMemoryAllocateInfo *info,
                                                       const VkAllocationCallbacks *memory, VkDeviceMemory *out) {
    VkMemoryAllocateInfo real_info = *info;
    for (const VkBaseInStructure *more = info->pNext; more; more = more->pNext)
        if (more->sType == VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT && info->memoryTypeIndex == ON_CARD_AND_SEEN) {
            fprintf(stderr, "card kinds: pages of the computer refused for memory of the card\n");
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
        }
    real_info.memoryTypeIndex = real_kind;
    return allocate_kind(device, &real_info, memory, out);
}
#define NEEDS(name, subject) \
    static PFN_##name real_##name; \
    static VKAPI_ATTR void VKAPI_CALL my_##name(VkDevice device, subject, VkMemoryRequirements *out) { \
        real_##name(device, of, out); \
        out->memoryTypeBits = bits_of(out->memoryTypeBits); \
    }
#define NEEDS2(name, type) \
    static PFN_##name real_##name; \
    static VKAPI_ATTR void VKAPI_CALL my_##name(VkDevice device, const type *of, VkMemoryRequirements2 *out) { \
        real_##name(device, of, out); \
        out->memoryRequirements.memoryTypeBits = bits_of(out->memoryRequirements.memoryTypeBits); \
    }
NEEDS(vkGetBufferMemoryRequirements, VkBuffer of)
NEEDS(vkGetImageMemoryRequirements, VkImage of)
NEEDS2(vkGetBufferMemoryRequirements2, VkBufferMemoryRequirementsInfo2)
NEEDS2(vkGetImageMemoryRequirements2, VkImageMemoryRequirementsInfo2)
NEEDS2(vkGetDeviceBufferMemoryRequirements, VkDeviceBufferMemoryRequirements)
NEEDS2(vkGetDeviceImageMemoryRequirements, VkDeviceImageMemoryRequirements)
static PFN_vkGetMemoryHostPointerPropertiesEXT host_pointer;
static VKAPI_ATTR VkResult VKAPI_CALL host_pointer_kinds(VkDevice device, VkExternalMemoryHandleTypeFlagBits type,
                                                         const void *at, VkMemoryHostPointerPropertiesEXT *out) {
    VkResult result = host_pointer(device, type, at, out);
    out->memoryTypeBits = bits_of(out->memoryTypeBits) & ~(1u << ON_CARD_AND_SEEN);
    return result;
}

// The function of the card in front of the found one, or the found one itself.
static PFN_vkVoidFunction kinds_for(const char *name, PFN_vkVoidFunction found) {
#define FRONT(text, keep, mine) if (!strcmp(name, text)) { keep = (void *)found; return (PFN_vkVoidFunction)mine; }
    FRONT("vkGetPhysicalDeviceMemoryProperties", memory_properties, kinds)
    FRONT("vkGetPhysicalDeviceMemoryProperties2", memory_properties2, kinds2)
    FRONT("vkGetPhysicalDeviceMemoryProperties2KHR", memory_properties2, kinds2)
    FRONT("vkAllocateMemory", allocate_kind, allocate_of_kind)
    FRONT("vkGetMemoryHostPointerPropertiesEXT", host_pointer, host_pointer_kinds)
#define FRONTS(name) FRONT(#name, real_##name, my_##name) FRONT(#name "KHR", real_##name, my_##name)
    FRONTS(vkGetBufferMemoryRequirements)
    FRONTS(vkGetImageMemoryRequirements)
    FRONTS(vkGetBufferMemoryRequirements2)
    FRONTS(vkGetImageMemoryRequirements2)
    FRONTS(vkGetDeviceBufferMemoryRequirements)
    FRONTS(vkGetDeviceImageMemoryRequirements)
    return found;
}
static PFN_vkGetDeviceProcAddr device_function;
static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL device_function_of_kinds(VkDevice device, const char *name) {
    PFN_vkVoidFunction found = device_function(device, name);
    return found ? kinds_for(name, found) : found;
}
