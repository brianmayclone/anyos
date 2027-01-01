// SPDX-License-Identifier: MIT
// How fast a card works, in numbers that can be compared: memory of the card, the way to the computer,
// and plain arithmetic. All of it once cold and again after SECONDS of work, when its clock has gone up.
// The times come from the card itself. PROOF_DEVICE chooses a device, as for the other proofs.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan.h>
#include "speed.comp.h"

#define OF_INSTANCE(F) F(EnumeratePhysicalDevices) F(GetPhysicalDeviceProperties) F(GetPhysicalDeviceQueueFamilyProperties) \
    F(GetPhysicalDeviceMemoryProperties) F(CreateDevice) F(GetDeviceProcAddr)
#define OF_DEVICE(F) F(GetDeviceQueue) F(CreateBuffer) F(GetBufferMemoryRequirements) F(AllocateMemory) F(BindBufferMemory) \
    F(CreateImage) F(GetImageMemoryRequirements) F(BindImageMemory) F(CreateShaderModule) F(CreateDescriptorSetLayout) \
    F(CreatePipelineLayout) F(CreateComputePipelines) F(CreateDescriptorPool) F(AllocateDescriptorSets) F(UpdateDescriptorSets) \
    F(CreateCommandPool) F(AllocateCommandBuffers) F(BeginCommandBuffer) F(EndCommandBuffer) F(CmdBindPipeline) \
    F(CmdBindDescriptorSets) F(CmdPushConstants) F(CmdDispatch) F(CmdCopyBuffer) F(CmdClearColorImage) F(CmdPipelineBarrier) \
    F(CreateQueryPool) F(CmdResetQueryPool) F(CmdWriteTimestamp) F(GetQueryPoolResults) F(QueueSubmit) F(QueueWaitIdle)
#define DECLARE(name) static PFN_vk##name vk##name;
OF_INSTANCE(DECLARE) OF_DEVICE(DECLARE)

static void say(const char *what, double value, const char *unit) {
    printf("SPEED %s %.1f %s\n", what, value, unit);
    fflush(stdout);
}
#define TRY(x) do { long r_ = (long)(x); if (r_) { printf("PROOF Speed FAIL line %d result %ld %s\n", __LINE__, r_, #x); fflush(stdout); exit(1); } } while (0)
#define NEED(x) TRY(!(x))

enum { BYTES = 64 << 20, SIDE = 2048, GROUPS = 16384 };
static VkPhysicalDevice card;
static VkDevice device;
static VkQueue queue;
static VkCommandBuffer list;
static VkQueryPool clocks;
static VkPipeline pipeline;
static VkPipelineLayout layout;
static VkDescriptorSet set;
static VkBuffer inner[2], outer[2];
static VkImage picture;
static double tick;
static uint32_t rounds = 256;

// A kind of memory with all of `wanted` and, if there is one, nothing of `without`
static VkDeviceMemory memory(VkMemoryRequirements need, VkMemoryPropertyFlags wanted, VkMemoryPropertyFlags without) {
    VkPhysicalDeviceMemoryProperties all;
    vkGetPhysicalDeviceMemoryProperties(card, &all);
    for (int strict = 1; strict >= 0; strict--)
        for (uint32_t i = 0; i < all.memoryTypeCount; i++) {
            const VkMemoryPropertyFlags has = all.memoryTypes[i].propertyFlags;
            if (!(need.memoryTypeBits >> i & 1) || (has & wanted) != wanted || (strict && has & without)) continue;
            VkDeviceMemory m;
            TRY(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, need.size, i}, 0, &m));
            return m;
        }
    NEED(!"memory");
    return 0;
}
static VkBuffer buffer(VkMemoryPropertyFlags wanted, VkMemoryPropertyFlags without) {
    VkBuffer b;
    VkMemoryRequirements need;
    TRY(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = BYTES,
        .usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT}, 0, &b));
    vkGetBufferMemoryRequirements(device, b, &need);
    TRY(vkBindBufferMemory(device, b, memory(need, wanted, without), 0));
    return b;
}
static void copy(VkBuffer from, VkBuffer to) { vkCmdCopyBuffer(list, from, to, 1, &(VkBufferCopy){0, 0, BYTES}); }
static void record(int what) {
    const VkImageSubresourceRange all = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    switch (what) {
    case 0: copy(inner[0], inner[1]); break;
    case 1: copy(inner[0], outer[0]); break;
    case 2: copy(outer[1], inner[1]); break;
    case 3: vkCmdClearColorImage(list, picture, VK_IMAGE_LAYOUT_GENERAL, &(VkClearColorValue){{.1f, .2f, .3f, 1}}, 1, &all); break;
    default:
        vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
        vkCmdBindDescriptorSets(list, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, 0);
        vkCmdPushConstants(list, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, 4, &rounds);
        vkCmdDispatch(list, GROUPS, 1, 1);
    }
}
// Seconds of the card for one piece of this work
static double timed(int what, int times) {
    const VkMemoryBarrier after = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, 0, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT};
    uint64_t at[2];
    TRY(vkBeginCommandBuffer(list, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
    vkCmdResetQueryPool(list, clocks, 0, 2);
    if (what == 3)
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, 0, 0, 0, 1,
            &(VkImageMemoryBarrier){VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, .dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT, .newLayout = VK_IMAGE_LAYOUT_GENERAL,
                .srcQueueFamilyIndex = ~0u, .dstQueueFamilyIndex = ~0u, .image = picture, .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}});
    vkCmdWriteTimestamp(list, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, clocks, 0);
    for (int i = 0; i < times; i++) {
        record(what);
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1, &after, 0, 0, 0, 0);
    }
    vkCmdWriteTimestamp(list, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, clocks, 1);
    TRY(vkEndCommandBuffer(list));
    TRY(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &list}, 0));
    TRY(vkQueueWaitIdle(queue));
    TRY(vkGetQueryPoolResults(device, clocks, 0, 2, sizeof at, at, 8, VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT));
    return (double)(at[1] - at[0]) * tick / times;
}
static double clock_s(void) {
    LARGE_INTEGER n, f;
    QueryPerformanceCounter(&n), QueryPerformanceFrequency(&f);
    return (double)n.QuadPart / (double)f.QuadPart;
}
static void all(const char *when) {
    static const char *const names[] = {"card to card", "card to computer", "computer to card", "clear picture"};
    char what[64];
    for (int i = 0; i < 4; i++) {
        snprintf(what, sizeof what, "%s: %s", when, names[i]);
        say(what, (i == 3 ? 8. * SIDE * SIDE : BYTES) / timed(i, i == 3 ? 16 : 4) / 1e9, "GB/s");
    }
    snprintf(what, sizeof what, "%s: arithmetic", when);
    say(what, GROUPS * 64. * rounds * 32 / timed(4, 2) / 1e9, "GFLOP/s");
}

int main(int argc, char **argv) {
    const double warm = argc > 1 ? atof(argv[1]) : 5;
    HMODULE lib = LoadLibraryA("vulkan-1.dll");
    NEED(lib);
    union { FARPROC p; PFN_vkGetInstanceProcAddr f; } get = {GetProcAddress(lib, "vkGetInstanceProcAddr")};
    NEED(get.p);
    PFN_vkGetInstanceProcAddr of = get.f;
    PFN_vkCreateInstance create = (PFN_vkCreateInstance)of(0, "vkCreateInstance");
    VkInstance instance;
    TRY(create(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &(VkApplicationInfo){
        VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_0}}, 0, &instance));
#define GET_I(name) NEED(vk##name = (PFN_vk##name)of(instance, "vk" #name));
    OF_INSTANCE(GET_I)
    VkPhysicalDevice found[8];
    VkPhysicalDeviceProperties about;
    uint32_t count = 8, chosen = 0, family = 0;
    const VkResult listed = vkEnumeratePhysicalDevices(instance, &count, found);
    NEED((listed == VK_SUCCESS || listed == VK_INCOMPLETE) && count);
    const char *number = getenv("PROOF_DEVICE");
    if (number) chosen = (uint32_t)atoi(number);
    else for (uint32_t i = count; i--;) {
        vkGetPhysicalDeviceProperties(found[i], &about);
        if (about.deviceType != VK_PHYSICAL_DEVICE_TYPE_CPU) chosen = i;
    }
    NEED(chosen < count);
    card = found[chosen];
    vkGetPhysicalDeviceProperties(card, &about);
    printf("PROOF Speed card \"%s\" %04x:%04x\n", about.deviceName, about.vendorID, about.deviceID);
    tick = about.limits.timestampPeriod * 1e-9;
    VkPhysicalDeviceMemoryProperties kinds;
    vkGetPhysicalDeviceMemoryProperties(card, &kinds);
    for (uint32_t i = 0; i < kinds.memoryHeapCount; i++)
        printf("SPEED heap %u: %llu MiB, flags %x\n", i, (unsigned long long)kinds.memoryHeaps[i].size >> 20, kinds.memoryHeaps[i].flags);
    for (uint32_t i = 0; i < kinds.memoryTypeCount; i++)
        printf("SPEED memory %u: heap %u, flags %x\n", i, kinds.memoryTypes[i].heapIndex, kinds.memoryTypes[i].propertyFlags);
    VkQueueFamilyProperties families[16];
    count = 16;
    vkGetPhysicalDeviceQueueFamilyProperties(card, &count, families);
    while (family < count && (families[family].queueFlags & 3) != 3) family++;
    NEED(family < count && families[family].timestampValidBits);
    TRY(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = family, .queueCount = 1, .pQueuePriorities = (float[]){1}}}, 0, &device));
#define GET_D(name) NEED(vk##name = (PFN_vk##name)vkGetDeviceProcAddr(device, "vk" #name));
    OF_DEVICE(GET_D)
    vkGetDeviceQueue(device, family, 0, &queue);
    for (int i = 0; i < 2; i++) {
        inner[i] = buffer(VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT);
        outer[i] = buffer(VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    }
    VkMemoryRequirements need;
    TRY(vkCreateImage(device, &(VkImageCreateInfo){VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .imageType = VK_IMAGE_TYPE_2D, .format = VK_FORMAT_R16G16B16A16_SFLOAT,
        .extent = {SIDE, SIDE, 1}, .mipLevels = 1, .arrayLayers = 1, .samples = 1, .usage = VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_STORAGE_BIT}, 0, &picture));
    vkGetImageMemoryRequirements(device, picture, &need);
    TRY(vkBindImageMemory(device, picture, memory(need, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT), 0));
    VkShaderModule module;
    VkDescriptorSetLayout sets;
    VkDescriptorPool pool;
    VkCommandPool lists;
    TRY(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = sizeof speed_comp, .pCode = speed_comp}, 0, &module));
    TRY(vkCreateDescriptorSetLayout(device, &(VkDescriptorSetLayoutCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 1,
        .pBindings = &(VkDescriptorSetLayoutBinding){0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, 0}}, 0, &sets));
    TRY(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &sets,
        .pushConstantRangeCount = 1, .pPushConstantRanges = &(VkPushConstantRange){VK_SHADER_STAGE_COMPUTE_BIT, 0, 4}}, 0, &layout));
    TRY(vkCreateComputePipelines(device, 0, 1, &(VkComputePipelineCreateInfo){VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .stage = {
        VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT, .module = module, .pName = "main"}, .layout = layout}, 0, &pipeline));
    TRY(vkCreateDescriptorPool(device, &(VkDescriptorPoolCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 1, .poolSizeCount = 1,
        .pPoolSizes = &(VkDescriptorPoolSize){VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}}, 0, &pool));
    TRY(vkAllocateDescriptorSets(device, &(VkDescriptorSetAllocateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, 0, pool, 1, &sets}, &set));
    vkUpdateDescriptorSets(device, 1, &(VkWriteDescriptorSet){VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set, .descriptorCount = 1,
        .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .pBufferInfo = &(VkDescriptorBufferInfo){inner[0], 0, VK_WHOLE_SIZE}}, 0, 0);
    TRY(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, 0, VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, family}, 0, &lists));
    TRY(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, 0, lists, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}, &list));
    TRY(vkCreateQueryPool(device, &(VkQueryPoolCreateInfo){VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO, .queryType = VK_QUERY_TYPE_TIMESTAMP, .queryCount = 2}, 0, &clocks));
    // About 5 ms of arithmetic, whatever the card
    for (double took = timed(4, 1); took < .004 && rounds < 1 << 20; took = timed(4, 1)) rounds *= 2;
    all("cold");
    // Every half second, to see a clock go up
    double begun = clock_s(), next = begun + .5;
    while (clock_s() - begun < warm) {
        const double took = timed(4, 4);
        if (clock_s() < next) continue;
        next += .5;
        say("working: arithmetic", GROUPS * 64. * rounds * 32 / took / 1e9, "GFLOP/s");
    }
    all("warm");
    puts("PROOF Speed PASS");
    return 0;
}
