// SPDX-License-Identifier: MIT
// Exercise the real Vulkan loader and each compute-capable ICD, including
// CPU devices. No driver-specific API or display connection is required.
#define _POSIX_C_SOURCE 200809L
#include <time.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>
#include <vulkan/vulkan.h>
#ifdef TEST_GRID
#include "linux_grid_spv.h"
enum { LOCAL_SIZE = 32 };
#elif defined(TEST_PARAMS)
#include "lxe_vk_icd_spv.h"
enum { LOCAL_SIZE = 64 };
#else
#include "linux_vulkan_spv.h"
enum { LOCAL_SIZE = 64 };
#endif

#define VK(call) do { \
    VkResult result = (call); \
    if (result != VK_SUCCESS) { \
        fprintf(stderr, "LXE_VK_ERROR %s = %d\n", #call, result); \
        exit(1); \
    } \
} while (0)

enum { WORDS = 4096, BYTES = WORDS * sizeof(uint32_t) };

#ifdef TEST_PERF
static uint64_t now_ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) exit(2);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
#endif

static void dispatch(VkPhysicalDevice physical, uint32_t family) {
    float priority = 1.0f;
    VkDeviceQueueCreateInfo queues = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueFamilyIndex = family, .queueCount = 1, .pQueuePriorities = &priority,
    };
    VkDeviceCreateInfo device_info = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        .queueCreateInfoCount = 1, .pQueueCreateInfos = &queues,
    };
    VkDevice device;
    VK(vkCreateDevice(physical, &device_info, NULL, &device));
    VkQueue queue;
    vkGetDeviceQueue(device, family, 0, &queue);

    VkBufferCreateInfo buffer_info = {
        .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
        .size = BYTES, .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT |
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    };
    VkBuffer buffer;
    VK(vkCreateBuffer(device, &buffer_info, NULL, &buffer));
    VkMemoryRequirements req;
    vkGetBufferMemoryRequirements(device, buffer, &req);
    VkPhysicalDeviceMemoryProperties mem;
    vkGetPhysicalDeviceMemoryProperties(physical, &mem);
    VkMemoryPropertyFlags flags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                  VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
    uint32_t type;
    for (type = 0; type < mem.memoryTypeCount; ++type) {
        if ((req.memoryTypeBits & (1u << type)) &&
            (mem.memoryTypes[type].propertyFlags & flags) == flags) break;
    }
    if (type == mem.memoryTypeCount) {
        fputs("LXE_VK_ERROR no coherent host memory for storage buffer\n", stderr);
        exit(1);
    }
    VkMemoryAllocateInfo alloc = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
        .allocationSize = req.size, .memoryTypeIndex = type,
    };
    VkDeviceMemory memory;
    VK(vkAllocateMemory(device, &alloc, NULL, &memory));
    VK(vkBindBufferMemory(device, buffer, memory, 0));
    void *mapped;
    VK(vkMapMemory(device, memory, 0, BYTES, 0, &mapped));
    uint32_t *words = mapped;
    for (uint32_t i = 0; i < WORDS; ++i) words[i] = i + 17;

    VkDescriptorSetLayoutBinding binding = {
        .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .descriptorCount = 1,
        .stageFlags = VK_SHADER_STAGE_COMPUTE_BIT,
    };
    VkDescriptorSetLayoutCreateInfo set_info = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
        .bindingCount = 1, .pBindings = &binding,
    };
    VkDescriptorSetLayout set_layout;
    VK(vkCreateDescriptorSetLayout(device, &set_info, NULL, &set_layout));
    VkDescriptorPoolSize size = { VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1 };
    VkDescriptorPoolCreateInfo pool_info = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        .maxSets = 1, .poolSizeCount = 1, .pPoolSizes = &size,
    };
    VkDescriptorPool pool;
    VK(vkCreateDescriptorPool(device, &pool_info, NULL, &pool));
    VkDescriptorSetAllocateInfo set_alloc = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        .descriptorPool = pool, .descriptorSetCount = 1, .pSetLayouts = &set_layout,
    };
    VkDescriptorSet set;
    VK(vkAllocateDescriptorSets(device, &set_alloc, &set));
    VkDescriptorBufferInfo range = { buffer, 0, BYTES };
    VkWriteDescriptorSet write = {
        .sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set,
        .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .descriptorCount = 1,
        .pBufferInfo = &range,
    };
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);

    VkShaderModuleCreateInfo module_info = {
        .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
        .codeSize = sizeof(shader), .pCode = shader,
    };
    VkShaderModule module;
    VK(vkCreateShaderModule(device, &module_info, NULL, &module));
#ifdef TEST_PARAMS
    VkPushConstantRange params = { VK_SHADER_STAGE_COMPUTE_BIT, 0, 128 };
    const uint32_t factor = 5, bias = 27, bias2 = 9, mask = 0x80000021;
    VkSpecializationMapEntry entry = { 7, 0, sizeof(factor) };
    VkSpecializationInfo spec = { 1, &entry, sizeof(factor), &factor };
#endif
    VkPipelineLayoutCreateInfo layout_info = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        .setLayoutCount = 1, .pSetLayouts = &set_layout,
#ifdef TEST_PARAMS
        .pushConstantRangeCount = 1, .pPushConstantRanges = &params,
#endif
    };
    VkPipelineLayout layout;
    VK(vkCreatePipelineLayout(device, &layout_info, NULL, &layout));
    VkComputePipelineCreateInfo pipeline_info = {
        .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
        .stage = {
            .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            .stage = VK_SHADER_STAGE_COMPUTE_BIT, .module = module, .pName = "main",
#ifdef TEST_PARAMS
            .pSpecializationInfo = &spec,
#endif
        },
        .layout = layout,
    };
    VkPipeline pipeline;
    VK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline_info, NULL, &pipeline));

    VkCommandPoolCreateInfo commands = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .queueFamilyIndex = family,
    };
    VkCommandPool command_pool;
    VK(vkCreateCommandPool(device, &commands, NULL, &command_pool));
    VkCommandBufferAllocateInfo cmd_alloc = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = command_pool,
        .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY, .commandBufferCount = 1,
    };
    VkCommandBuffer cmd;
    VK(vkAllocateCommandBuffers(device, &cmd_alloc, &cmd));
    VkCommandBufferBeginInfo begin = { .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO };
    VK(vkBeginCommandBuffer(cmd, &begin));
#ifdef TEST_GRID
    uint32_t upload[WORDS];
    for (uint32_t i = 0; i < WORDS; ++i) upload[i] = i + 17;
    vkCmdUpdateBuffer(cmd, buffer, 0, BYTES, upload);
    upload[0] = 0;
    for (uint32_t i = 0; i < WORDS; ++i) words[i] = 0;
    VkMemoryBarrier consume = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT, .dstAccessMask = VK_ACCESS_SHADER_READ_BIT,
    };
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         0, 1, &consume, 0, NULL, 0, NULL);
#endif
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
#ifdef TEST_PARAMS
    vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, 4, &bias);
    vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 124, 4, &mask);
    vkCmdDispatch(cmd, WORDS / LOCAL_SIZE, 1, 1);
    VkMemoryBarrier next = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT, .dstAccessMask = VK_ACCESS_SHADER_READ_BIT,
    };
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1, &next, 0, NULL, 0, NULL);
    vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, 4, &bias2);
#endif
    vkCmdDispatch(cmd, WORDS / LOCAL_SIZE, 1, 1);
    VkMemoryBarrier readback = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT, .dstAccessMask = VK_ACCESS_HOST_READ_BIT,
    };
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                         0, 1, &readback, 0, NULL, 0, NULL);
    VK(vkEndCommandBuffer(cmd));
    VkSubmitInfo submit = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cmd,
    };
    VK(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE));
    VK(vkQueueWaitIdle(queue));
    for (uint32_t i = 0; i < WORDS; ++i) {
#ifdef TEST_GRID
        uint32_t t = (i + 17 + 123) ^ (i << 2);
        uint32_t expected = ((t >> 1) | 0x80000000u) - (i & 15u);
#elif defined(TEST_PARAMS)
        uint32_t a = i + 17 + bias;
        uint32_t b = ((a * factor) ^ mask) + a + i + bias2;
        uint32_t expected = ((b * factor) ^ mask) + b + i;
#else
        uint32_t expected = ((i + 17) * 33) ^ i;
#endif
        if (words[i] != expected) {
            fprintf(stderr, "LXE_VK_ERROR word %u got %u expected %u\n", i, words[i], expected);
            exit(1);
        }
    }
#ifdef TEST_PERF
    // Time only warm, synchronous submissions. Include readback and exclude
    // all reference calculations, pipeline creation and initial compilation.
    enum { SAMPLES = 7, REPEATS = 64 };
    uint64_t times[SAMPLES];
    for (unsigned sample = 0; sample < SAMPLES; ++sample) {
        for (uint32_t i = 0; i < WORDS; ++i) words[i] = i + sample;
        uint64_t start = now_ns();
        for (unsigned pass = 0; pass < REPEATS; ++pass) {
            VK(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE));
            VK(vkQueueWaitIdle(queue));
        }
        uint64_t end = now_ns();
        if (end <= start) exit(3);
        uint64_t elapsed = end - start;
        for (uint32_t i = 0; i < WORDS; ++i) {
            uint32_t expected = i + sample;
            for (unsigned pass = 0; pass < REPEATS; ++pass)
                expected = expected * 33u ^ i;
            if (words[i] != expected) {
                fprintf(stderr, "LXE_VK_ERROR sample %u word %u\n", sample, i);
                exit(1);
            }
        }
        unsigned j = sample;
        while (j && elapsed < times[j - 1]) {
            times[j] = times[j - 1];
            --j;
        }
        times[j] = elapsed;
        printf("LXE_VK_SAMPLE batch=%u elapsed_ns=%llu\n", sample, (unsigned long long)elapsed);
    }
    printf("LXE_VK_PERF samples=%u repeats=%u words=%u median_ns=%llu\n",
           SAMPLES, REPEATS, WORDS, (unsigned long long)(times[SAMPLES / 2] / REPEATS));
#endif
    vkDestroyCommandPool(device, command_pool, NULL);
    vkDestroyPipeline(device, pipeline, NULL);
    vkDestroyPipelineLayout(device, layout, NULL);
    vkDestroyShaderModule(device, module, NULL);
    vkDestroyDescriptorPool(device, pool, NULL);
    vkDestroyDescriptorSetLayout(device, set_layout, NULL);
    vkUnmapMemory(device, memory);
    vkDestroyBuffer(device, buffer, NULL);
    vkFreeMemory(device, memory, NULL);
    vkDestroyDevice(device, NULL);
}

int main(void) {
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    struct stat status;
    if (!geteuid() || !runtime || *runtime != '/' || lstat(runtime, &status) ||
        !S_ISDIR(status.st_mode) || (status.st_mode & 0777) != 0700 || status.st_uid != geteuid()) {
        fputs("LXE_VK_ERROR expected a private runtime directory\n", stderr);
        return 2;
    }
    VkInstanceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO };
    VkInstance instance;
    VK(vkCreateInstance(&info, NULL, &instance));
    uint32_t count, tested = 0;
    VK(vkEnumeratePhysicalDevices(instance, &count, NULL));
    if (!count) return 3;
    VkPhysicalDevice devices[count];
    VK(vkEnumeratePhysicalDevices(instance, &count, devices));
    for (uint32_t i = 0; i < count; ++i) {
        VkPhysicalDeviceProperties props;
        vkGetPhysicalDeviceProperties(devices[i], &props);
        uint32_t families;
        vkGetPhysicalDeviceQueueFamilyProperties(devices[i], &families, NULL);
        VkQueueFamilyProperties queues[families];
        vkGetPhysicalDeviceQueueFamilyProperties(devices[i], &families, queues);
        for (uint32_t j = 0; j < families; ++j) {
            if (!(queues[j].queueFlags & VK_QUEUE_COMPUTE_BIT)) continue;
            printf("LXE_VK_DEVICE type=%u name=%s\n", props.deviceType, props.deviceName);
            fflush(stdout);
            dispatch(devices[i], j);
            ++tested;
            break;
        }
    }
    vkDestroyInstance(instance, NULL);
    if (!tested) return 4;
    printf("LXE_VK_OK devices=%u words=%u\n", tested, WORDS);
    return 0;
}
