// SPDX-License-Identifier: MIT
// Run with tests/compat/lxe_vk_icd.sh on a Linux x86-64 build host.
// Use the real loader, ICD and compiler. Only the test copy of compute.c
// redirects the anyOS syscall. The transport inspects inputs, never runs code.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

enum { BYTES = 16384, MEMORY_OFFSET = 64, SET_OFFSET = 128 };

#ifdef TEST_TRANSPORT
#include <stdarg.h>

long test_gpu_syscall(long number, ...) {
    assert(number == 0x41594750);
    va_list args;
    va_start(args, number);
    long op = va_arg(args, long);
    if (!op) {
        va_end(args);
        return getenv("LXE_TEST_NO_DEVICE") ? 0 : 16;
    }
    if (op == 8) {
        uint32_t *info = va_arg(args, uint32_t *);
        assert(va_arg(args, size_t) == 32 && va_arg(args, long) == 1 && !va_arg(args, long));
        va_end(args);
        if (getenv("LXE_TEST_LEGACY")) return -1;
        info[0] = 1;
        info[1] = 32;
        info[2] = 16;
        info[3] = 1 | 4;
        info[4] = 0x10501af4;
        return 32;
    }
    assert(op == 16);
    const uint32_t *grid = va_arg(args, const uint32_t *);
    long length = va_arg(args, long);
    uint32_t *data = va_arg(args, void *);
    uint64_t packed = va_arg(args, uint64_t);
    va_end(args);
    assert(length > 3 && length <= 31 && grid[0] == 0x31444741 && grid[1] == 64);

    static unsigned snapshots;
    if (packed >> 32 == 5) {
        // Inspect lowered instructions only. Two submissions must reuse the
        // exact same captured values, including the first two equal grids.
        unsigned i = snapshots++ % 8;
        uint32_t expected[] = {i < 2 ? 11 : i + 10, i < 3 ? 33 : 17, i < 3 ? 71 : 93};
        unsigned literals = 0;
        assert(length == 19);
        for (long j = 3; j < length; j += 2) {
            if (grid[j]) continue;
            assert(literals < 3 && grid[j + 1] == expected[literals]);
            ++literals;
        }
        assert(literals == 3);
        return 0;
    }
    assert(snapshots == 16);
    // Check snapshots of both descriptor sets and two command buffers.
    // The final submission repeats the last command and fails in transport.
    static unsigned calls;
    const unsigned groups[] = {64, 3, 2, 2};
    assert(calls < 4 && packed >> 32 == groups[calls]);
    unsigned offset = calls == 1 ? SET_OFFSET : 0;
    assert((uint32_t)packed == BYTES - offset);
    assert(data[0] == 17 + offset / 4 && data[(BYTES - offset) / 4 - 1] == 4112);
    return ++calls == 4 ? -1 : 0;
}

#else
#include <string.h>
#include <vulkan/vulkan.h>
#include "linux_vulkan_spv.h"
#include "params.h"

#define OK(call) assert((call) == VK_SUCCESS)
#define TYPE(t) .sType = VK_STRUCTURE_TYPE_##t

static void check_constants(VkDevice device, VkQueue queue, VkCommandBuffer cmd,
                            VkDescriptorSet set, VkDescriptorSetLayout set_layout) {
    VkPushConstantRange range = {VK_SHADER_STAGE_COMPUTE_BIT, 0, 128};
    VkPipelineLayoutCreateInfo info = {
        TYPE(PIPELINE_LAYOUT_CREATE_INFO), .setLayoutCount = 1, .pSetLayouts = &set_layout,
        .pushConstantRangeCount = 1, .pPushConstantRanges = &range,
    };
    VkPipelineLayout layout;
    range.size = 132;
    assert(vkCreatePipelineLayout(device, &info, NULL, &layout) == VK_ERROR_FEATURE_NOT_PRESENT);
    range.size = 128;
    OK(vkCreatePipelineLayout(device, &info, NULL, &layout));
    VkShaderModuleCreateInfo code = {
        TYPE(SHADER_MODULE_CREATE_INFO), .pCode = params, .codeSize = sizeof(params),
    };
    VkShaderModule shader_module;
    OK(vkCreateShaderModule(device, &code, NULL, &shader_module));
    VkComputePipelineCreateInfo pipeline = {
        TYPE(COMPUTE_PIPELINE_CREATE_INFO), .layout = layout,
        .stage = { TYPE(PIPELINE_SHADER_STAGE_CREATE_INFO), .stage = VK_SHADER_STAGE_COMPUTE_BIT,
                   .module = shader_module, .pName = "main" },
    };
    VkPipeline normal, custom;
    uint8_t bytes[] = {0, 17, 0, 0, 0};
    VkSpecializationMapEntry entry = {7, 1, 4};
    VkSpecializationInfo spec = {1, &entry, sizeof(bytes) - 1, bytes};
    pipeline.stage.pSpecializationInfo = &spec;
    assert(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline, NULL, &custom)
           == VK_ERROR_FEATURE_NOT_PRESENT);
    spec.dataSize = sizeof(bytes);
    OK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline, NULL, &custom));
    bytes[1] = 45;
    pipeline.stage.pSpecializationInfo = NULL;
    OK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline, NULL, &normal));
    vkDestroyShaderModule(device, shader_module, NULL);

    VkCommandBufferBeginInfo begin = { TYPE(COMMAND_BUFFER_BEGIN_INFO) };
    OK(vkBeginCommandBuffer(cmd, &begin));
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, normal);
    uint32_t data[32] = { [0] = 11, [31] = 71 };
    vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(data), data);
    for (unsigned i = 0; i < 8; ++i) {
        if (i == 3) {
            vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, custom);
            data[31] = 93;
            vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 124, 4, &data[31]);
        }
        if (i >= 2) {
            data[0] = i + 10;
            vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, 4, data);
        }
        vkCmdDispatch(cmd, 5, 1, 1);
    }
    OK(vkEndCommandBuffer(cmd));
    VkSubmitInfo submit = { TYPE(SUBMIT_INFO), .commandBufferCount = 1, .pCommandBuffers = &cmd };
    OK(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE));
    OK(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE));
    OK(vkResetCommandBuffer(cmd, 0));
    OK(vkBeginCommandBuffer(cmd, &begin));
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, normal);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
    vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, 4, data);
    vkCmdDispatch(cmd, 5, 1, 1); // mask was not initialized after reset
    assert(vkEndCommandBuffer(cmd) != VK_SUCCESS);
    OK(vkResetCommandBuffer(cmd, VK_COMMAND_BUFFER_RESET_RELEASE_RESOURCES_BIT));
    vkDestroyPipeline(device, normal, NULL);
    vkDestroyPipeline(device, custom, NULL);
    vkDestroyPipelineLayout(device, layout, NULL);
    puts("PASS push snapshots, partial updates, specialization and repeated grid submissions");
}

int main(void) {
    VkInstanceCreateInfo instance_info = { TYPE(INSTANCE_CREATE_INFO) };
    VkInstance instance;
    OK(vkCreateInstance(&instance_info, NULL, &instance));
    uint32_t count = 0;
    VkResult status = vkEnumeratePhysicalDevices(instance, &count, NULL);
    if (getenv("LXE_TEST_NO_DEVICE")) {
        // Some loaders report VK_ERROR_INITIALIZATION_FAILED with no devices.
        assert(!count && (status == VK_SUCCESS || status == VK_ERROR_INITIALIZATION_FAILED));
        vkDestroyInstance(instance, NULL);
        puts("PASS unavailable backend exposes no devices");
        return 0;
    }
    assert(status == VK_SUCCESS && count == 1);
    VkPhysicalDevice physical;
    OK(vkEnumeratePhysicalDevices(instance, &count, &physical));
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(physical, &props);
    assert(!strcmp(props.deviceName, "anyOS Compute (experimental)"));
    if (getenv("LXE_TEST_LEGACY")) {
        assert(props.deviceType == VK_PHYSICAL_DEVICE_TYPE_OTHER && !props.vendorID && !props.deviceID);
    } else {
        assert(props.deviceType == VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU);
        assert(props.vendorID == 0x1af4 && props.deviceID == 0x1050);
    }
    assert(props.limits.maxComputeWorkGroupCount[1] == 1);
    assert(props.limits.maxPushConstantsSize == 128);

    float priority = 1;
    VkDeviceQueueCreateInfo q = {
        TYPE(DEVICE_QUEUE_CREATE_INFO), .queueCount = 1, .pQueuePriorities = &priority,
    };
    VkDeviceCreateInfo device_info = {
        TYPE(DEVICE_CREATE_INFO), .queueCreateInfoCount = 1, .pQueueCreateInfos = &q,
    };
    VkDevice device;
    OK(vkCreateDevice(physical, &device_info, NULL, &device));
    VkQueue queue;
    vkGetDeviceQueue(device, 0, 0, &queue);

    VkBufferCreateInfo buffer_info = {
        TYPE(BUFFER_CREATE_INFO), .size = BYTES,
        .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_SRC_BIT |
                 VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    };
    VkBuffer buffer;
    OK(vkCreateBuffer(device, &buffer_info, NULL, &buffer));
    VkMemoryAllocateInfo alloc = {
        TYPE(MEMORY_ALLOCATE_INFO), .allocationSize = BYTES + MEMORY_OFFSET,
    };
    VkDeviceMemory memory;
    OK(vkAllocateMemory(device, &alloc, NULL, &memory));
    OK(vkBindBufferMemory(device, buffer, memory, MEMORY_OFFSET));
    void *mapped;
    OK(vkMapMemory(device, memory, MEMORY_OFFSET, VK_WHOLE_SIZE, 0, &mapped));
    uint32_t *words = mapped;
    for (unsigned i = 0; i < BYTES / 4; ++i) words[i] = i + 17;
    VkMappedMemoryRange mapped_range = {
        TYPE(MAPPED_MEMORY_RANGE), .memory = memory, .offset = MEMORY_OFFSET, .size = VK_WHOLE_SIZE,
    };
    OK(vkFlushMappedMemoryRanges(device, 1, &mapped_range));

    VkDescriptorSetLayoutBinding binding = {
        .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .descriptorCount = 1,
        .stageFlags = VK_SHADER_STAGE_COMPUTE_BIT,
    };
    VkDescriptorSetLayoutCreateInfo set_info = {
        TYPE(DESCRIPTOR_SET_LAYOUT_CREATE_INFO), .bindingCount = 1, .pBindings = &binding,
    };
    VkDescriptorSetLayout layouts[2];
    OK(vkCreateDescriptorSetLayout(device, &set_info, NULL, &layouts[0]));
    layouts[1] = layouts[0];
    VkDescriptorPoolSize size = { VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 2 };
    VkDescriptorPoolCreateInfo pool_info = {
        TYPE(DESCRIPTOR_POOL_CREATE_INFO), .flags = VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT,
        .maxSets = 2, .poolSizeCount = 1, .pPoolSizes = &size,
    };
    VkDescriptorPool pool;
    OK(vkCreateDescriptorPool(device, &pool_info, NULL, &pool));
    VkDescriptorSetAllocateInfo sets_info = {
        TYPE(DESCRIPTOR_SET_ALLOCATE_INFO), .descriptorPool = pool,
        .descriptorSetCount = 2, .pSetLayouts = layouts,
    };
    VkDescriptorSet sets[2], extra[2];
    OK(vkAllocateDescriptorSets(device, &sets_info, sets));
    assert(vkAllocateDescriptorSets(device, &sets_info, extra) == VK_ERROR_OUT_OF_POOL_MEMORY);
    VkDescriptorBufferInfo range = { buffer, 0, VK_WHOLE_SIZE };
    VkWriteDescriptorSet write = {
        TYPE(WRITE_DESCRIPTOR_SET), .dstSet = sets[0], .descriptorCount = 1,
        .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, .pBufferInfo = &range,
    };
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);

    VkPipelineLayoutCreateInfo layout_info = {
        TYPE(PIPELINE_LAYOUT_CREATE_INFO), .setLayoutCount = 1, .pSetLayouts = layouts,
    };
    VkPipelineLayout layout;
    OK(vkCreatePipelineLayout(device, &layout_info, NULL, &layout));
    VkShaderModuleCreateInfo shader_info = {
        TYPE(SHADER_MODULE_CREATE_INFO), .pCode = shader, .codeSize = sizeof(shader) - 4,
    };
    VkShaderModule module;
    // Truncate the final instruction. Only the real compiler detects this.
    assert(vkCreateShaderModule(device, &shader_info, NULL, &module) == VK_ERROR_FEATURE_NOT_PRESENT);
    shader_info.codeSize = sizeof(shader);
    OK(vkCreateShaderModule(device, &shader_info, NULL, &module));
    VkComputePipelineCreateInfo pipeline_info = {
        TYPE(COMPUTE_PIPELINE_CREATE_INFO), .layout = layout,
        .stage = { TYPE(PIPELINE_SHADER_STAGE_CREATE_INFO), .stage = VK_SHADER_STAGE_COMPUTE_BIT,
                   .module = module, .pName = "main" },
    };
    VkPipeline pipeline;
    OK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &pipeline_info, NULL, &pipeline));
    vkDestroyShaderModule(device, module, NULL);

    VkCommandPoolCreateInfo commands = {
        TYPE(COMMAND_POOL_CREATE_INFO), .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
    };
    VkCommandPool command_pool;
    OK(vkCreateCommandPool(device, &commands, NULL, &command_pool));
    VkCommandBufferAllocateInfo cmd_alloc = {
        TYPE(COMMAND_BUFFER_ALLOCATE_INFO), .commandPool = command_pool, .commandBufferCount = 2,
    };
    VkCommandBuffer cmd[2];
    OK(vkAllocateCommandBuffers(device, &cmd_alloc, cmd));
    check_constants(device, queue, cmd[0], sets[0], layouts[0]);
    VkCommandBufferBeginInfo begin = { TYPE(COMMAND_BUFFER_BEGIN_INFO) };
    // Updates snapshot their source at record time. Copies and fills
    // become visible on submit only, even when reusing the same buffer.
    VkSubmitInfo transfer = { TYPE(SUBMIT_INFO), .commandBufferCount = 1, .pCommandBuffers = cmd };
    OK(vkBeginCommandBuffer(cmd[0], &begin));
    uint32_t upload[2] = {123, 456};
    vkCmdUpdateBuffer(cmd[0], buffer, 4, sizeof(upload), upload);
    upload[0] = 789;
    vkCmdFillBuffer(cmd[0], buffer, BYTES - 8, VK_WHOLE_SIZE, 0x13572468);
    VkBufferCopy regions[] = {{4, 12, 8}, {BYTES - 8, 20, 4}};
    vkCmdCopyBuffer(cmd[0], buffer, buffer, 2, regions);
    OK(vkEndCommandBuffer(cmd[0]));
    assert(words[1] == 18 && words[5] == 22);
    OK(vkQueueSubmit(queue, 1, &transfer, VK_NULL_HANDLE));
    assert(words[0] == 17 && words[1] == 123 && words[2] == 456);
    assert(words[3] == 123 && words[4] == 456 && words[5] == 0x13572468);
    assert(words[BYTES / 4 - 1] == 0x13572468);
    OK(vkBeginCommandBuffer(cmd[0], &begin));
    vkCmdUpdateBuffer(cmd[0], buffer, BYTES - 4, sizeof(upload), upload);
    assert(vkEndCommandBuffer(cmd[0]) != VK_SUCCESS);
    OK(vkResetCommandBuffer(cmd[0], VK_COMMAND_BUFFER_RESET_RELEASE_RESOURCES_BIT));
    for (unsigned i = 0; i < BYTES / 4; ++i) words[i] = i + 17;
    VkSubmitInfo submit[2];
    for (unsigned i = 0; i < 2; ++i) {
        OK(vkBeginCommandBuffer(cmd[i], &begin));
        vkCmdBindPipeline(cmd[i], VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
        vkCmdBindDescriptorSets(cmd[i], VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, sets, 0, NULL);
        vkCmdDispatch(cmd[i], i ? 2 : 64, 1, 1);
        if (!i) {
            vkCmdBindDescriptorSets(cmd[i], VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, sets + 1, 0, NULL);
            vkCmdDispatch(cmd[i], 3, 1, 1);
            vkCmdDispatch(cmd[i], 0, 1, 1);
        }
        OK(vkEndCommandBuffer(cmd[i]));
        submit[i] = (VkSubmitInfo){ TYPE(SUBMIT_INFO), .commandBufferCount = 1, .pCommandBuffers = cmd + i };
    }

    VkFenceCreateInfo fence_info = { TYPE(FENCE_CREATE_INFO) };
    VkFence fences[2];
    OK(vkCreateFence(device, &fence_info, NULL, fences));
    fence_info.flags = VK_FENCE_CREATE_SIGNALED_BIT;
    OK(vkCreateFence(device, &fence_info, NULL, fences + 1));
    assert(vkGetFenceStatus(device, fences[0]) == VK_NOT_READY);
    OK(vkWaitForFences(device, 2, fences, VK_FALSE, 0));
    assert(vkWaitForFences(device, 2, fences, VK_TRUE, 10000) == VK_TIMEOUT);

    // Resolve descriptor contents at submission. Reject overflow before
    // sending even the first command in the batch.
    write.dstSet = sets[1];
    range.offset = UINT64_MAX - 3;
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);
    assert(vkQueueSubmit(queue, 2, submit, fences[0]) != VK_SUCCESS);
    assert(vkGetFenceStatus(device, fences[0]) == VK_NOT_READY);
    // A valid range that is one word too small must also reject the
    // entire batch. No prior dispatch, signal or lost device is allowed.
    range.offset = SET_OFFSET;
    range.range = 3 * 64 * 4 - 4;
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);
    assert(vkQueueSubmit(queue, 2, submit, fences[0]) == VK_ERROR_INITIALIZATION_FAILED);
    assert(vkGetFenceStatus(device, fences[0]) == VK_NOT_READY);
    range.range = VK_WHOLE_SIZE;
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);
    OK(vkQueueSubmit(queue, 2, submit, fences[0]));
    OK(vkWaitForFences(device, 2, fences, VK_TRUE, 0));
    OK(vkResetFences(device, 2, fences));
    assert(vkWaitForFences(device, 2, fences, VK_FALSE, 0) == VK_TIMEOUT);
    OK(vkInvalidateMappedMemoryRanges(device, 1, &mapped_range));
    for (unsigned i = 0; i < BYTES / 4; ++i) assert(words[i] == i + 17);
    OK(vkResetCommandBuffer(cmd[0], VK_COMMAND_BUFFER_RESET_RELEASE_RESOURCES_BIT));
    OK(vkBeginCommandBuffer(cmd[0], &begin));
    vkCmdBindPipeline(cmd[0], VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    vkCmdBindDescriptorSets(cmd[0], VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, sets, 0, NULL);
    vkCmdDispatch(cmd[0], 1, 2, 1);
    assert(vkEndCommandBuffer(cmd[0]) == VK_ERROR_FEATURE_NOT_PRESENT);
    OK(vkResetCommandPool(device, command_pool, VK_COMMAND_POOL_RESET_RELEASE_RESOURCES_BIT));
    vkFreeCommandBuffers(device, command_pool, 1, cmd + 1);
    OK(vkFreeDescriptorSets(device, pool, 1, sets));
    OK(vkResetDescriptorPool(device, pool, 0));
    OK(vkAllocateDescriptorSets(device, &sets_info, sets));
    write.dstSet = sets[0];
    range.offset = 0;
    vkUpdateDescriptorSets(device, 1, &write, 0, NULL);
    OK(vkBeginCommandBuffer(cmd[0], &begin));
    vkCmdBindPipeline(cmd[0], VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    vkCmdBindDescriptorSets(cmd[0], VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, sets, 0, NULL);
    vkCmdDispatch(cmd[0], 2, 1, 1);
    OK(vkEndCommandBuffer(cmd[0]));
    assert(vkQueueSubmit(queue, 1, submit, fences[0]) == VK_ERROR_DEVICE_LOST);
    assert(vkGetFenceStatus(device, fences[0]) == VK_ERROR_DEVICE_LOST);
    assert(vkWaitForFences(device, 1, fences, VK_TRUE, 1000000) == VK_ERROR_DEVICE_LOST);
    assert(vkQueueWaitIdle(queue) == VK_ERROR_DEVICE_LOST);
    vkDestroyFence(device, fences[0], NULL);
    vkDestroyFence(device, fences[1], NULL);
    vkDestroyCommandPool(device, command_pool, NULL);
    vkDestroyPipeline(device, pipeline, NULL);
    vkDestroyPipelineLayout(device, layout, NULL);
    vkDestroyDescriptorPool(device, pool, NULL);
    vkDestroyDescriptorSetLayout(device, layouts[0], NULL);
    vkDestroyBuffer(device, buffer, NULL);
    vkUnmapMemory(device, memory);
    vkFreeMemory(device, memory, NULL);
    vkDestroyDevice(device, NULL);
    vkDestroyInstance(instance, NULL);
    puts("PASS LXE ICD loader, SPIR-V lowering, offsets, batches, fences, pool reuse and errors");
    return 0;
}
#endif
