// Opacity micromaps of a Vulkan driver, compared with the reference code of the
// extension: micromap DRIVER.so. Every small part of every triangle gets a ray.
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <hardware/hwvulkan.h>
#include "rays.h"

#define NEED(x) do { VkResult r_ = (x); if (r_) { printf("MICROMAP_FAIL %s: %d\n", #x, r_); exit(1); } } while (0)
#define DEV(name) PFN_vk##name name = (PFN_vk##name)get_device(device, "vk" #name); if (!name) { puts("MICROMAP_FAIL no " #name); return 1; }
#define INST(name) PFN_vk##name name = (PFN_vk##name)get(instance, "vk" #name)

enum { MAPS = 14, TRIANGLES = 16, BASE = 2 }; // the last four triangles have special values
static uint8_t *memory; static uint64_t address, used = 256;

static uint64_t take(uint64_t size) { uint64_t at = used; used = (used + size + 255) & ~255ull; if (used > 256 << 20) { puts("MICROMAP_FAIL memory"); exit(1); } return at; }

// The reference code of the specification.
static uint32_t curve(float u, float v, uint32_t level)
{
    uint32_t iu, iv, iw; float fu = u * (1u << level), fv = v * (1u << level);
    iu = (uint32_t)fu; iv = (uint32_t)fv;
    float uf = fu - (float)iu, vf = fv - (float)iv;
    if (iu >= (1u << level)) iu = (1u << level) - 1u;
    if (iv >= (1u << level)) iv = (1u << level) - 1u;
    uint32_t iuv = iu + iv;
    if (iuv >= (1u << level)) iu -= iuv - (1u << level) + 1u;
    iw = ~(iu + iv);
    if (uf + vf >= 1.0f && iuv < (1u << level) - 1u) --iw;
    uint32_t b0 = ~(iu ^ iw); b0 &= ((1u << level) - 1u);
    uint32_t t = (iu ^ iv) & b0, f = t;
    f ^= f >> 1u; f ^= f >> 2u; f ^= f >> 4u; f ^= f >> 8u;
    uint32_t b1 = ((f ^ iu) & ~b0) | t;
    b0 = (b0 | (b0 << 8u)) & 0x00ff00ffu; b0 = (b0 | (b0 << 4u)) & 0x0f0f0f0fu; b0 = (b0 | (b0 << 2u)) & 0x33333333u; b0 = (b0 | (b0 << 1u)) & 0x55555555u;
    b1 = (b1 | (b1 << 8u)) & 0x00ff00ffu; b1 = (b1 | (b1 << 4u)) & 0x0f0f0f0fu; b1 = (b1 | (b1 << 2u)) & 0x33333333u; b1 = (b1 | (b1 << 1u)) & 0x55555555u;
    return b0 | (b1 << 1u);
}

int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0);
    void *lib = dlopen(argv[1], RTLD_NOW); if (!lib) { printf("MICROMAP_FAIL %s\n", dlerror()); return 1; }
    struct hwvulkan_module_t *module = dlsym(lib, "HMI"); struct hwvulkan_device_t *hal;
    NEED(module->common.methods->open(&module->common, HWVULKAN_DEVICE_0, (struct hw_device_t **)&hal));
    PFN_vkGetInstanceProcAddr get = hal->GetInstanceProcAddr;
    VkInstance instance; VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    NEED(hal->CreateInstance(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app}, 0, &instance));
    INST(EnumeratePhysicalDevices); INST(CreateDevice); INST(GetDeviceProcAddr); INST(GetPhysicalDeviceFeatures2); INST(GetPhysicalDeviceProperties2);
    PFN_vkGetDeviceProcAddr get_device = GetDeviceProcAddr;
    uint32_t one = 1; VkPhysicalDevice gpu; EnumeratePhysicalDevices(instance, &one, &gpu);

    VkPhysicalDeviceOpacityMicromapFeaturesEXT fo = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_OPACITY_MICROMAP_FEATURES_EXT};
    VkPhysicalDeviceRayQueryFeaturesKHR fq = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR, &fo};
    VkPhysicalDeviceAccelerationStructureFeaturesKHR fa = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_FEATURES_KHR, &fq};
    VkPhysicalDeviceVulkan12Features f12 = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, &fa};
    VkPhysicalDeviceFeatures2 features = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, &f12};
    GetPhysicalDeviceFeatures2(gpu, &features);
    VkPhysicalDeviceOpacityMicromapPropertiesEXT po = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_OPACITY_MICROMAP_PROPERTIES_EXT};
    GetPhysicalDeviceProperties2(gpu, &(VkPhysicalDeviceProperties2){VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2, &po});
    printf("micromap %d, levels %u and %u\n", fo.micromap, po.maxOpacity2StateSubdivisionLevel, po.maxOpacity4StateSubdivisionLevel);
    if (!fo.micromap) { puts("MICROMAP_FAIL not offered"); return 1; }

    float priority = 1; const char *names[] = {"VK_KHR_acceleration_structure", "VK_KHR_ray_query", "VK_KHR_deferred_host_operations", "VK_EXT_opacity_micromap"};
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1, .pQueuePriorities = &priority};
    VkDevice device; NEED(CreateDevice(gpu, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, &features, .queueCreateInfoCount = 1, .pQueueCreateInfos = &qi, .enabledExtensionCount = 4, .ppEnabledExtensionNames = names}, 0, &device));
    DEV(GetDeviceQueue) DEV(CreateBuffer) DEV(AllocateMemory) DEV(BindBufferMemory) DEV(MapMemory) DEV(GetBufferDeviceAddress) DEV(CreateCommandPool) DEV(AllocateCommandBuffers) DEV(BeginCommandBuffer) DEV(EndCommandBuffer) DEV(QueueSubmit) DEV(QueueWaitIdle)
    DEV(CreateShaderModule) DEV(CreatePipelineLayout) DEV(CreateComputePipelines) DEV(CmdBindPipeline) DEV(CmdPushConstants) DEV(CmdDispatch) DEV(CreateMicromapEXT) DEV(DestroyMicromapEXT) DEV(GetMicromapBuildSizesEXT) DEV(CmdBuildMicromapsEXT) DEV(CmdCopyMicromapEXT) DEV(CmdCopyMicromapToMemoryEXT)
    DEV(CmdCopyMemoryToMicromapEXT) DEV(CmdWriteMicromapsPropertiesEXT) DEV(CreateQueryPool) DEV(GetQueryPoolResults) DEV(CreateAccelerationStructureKHR) DEV(GetAccelerationStructureBuildSizesKHR) DEV(CmdBuildAccelerationStructuresKHR) DEV(GetAccelerationStructureDeviceAddressKHR) DEV(CmdPipelineBarrier) DEV(GetDeviceMicromapCompatibilityEXT)

    VkQueue queue; GetDeviceQueue(device, 0, 0, &queue);
    VkBuffer buffer; NEED(CreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = 256 << 20, .usage = VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_STORAGE_BIT_KHR | VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_BIT_KHR | VK_BUFFER_USAGE_MICROMAP_STORAGE_BIT_EXT | VK_BUFFER_USAGE_MICROMAP_BUILD_INPUT_READ_ONLY_BIT_EXT}, 0, &buffer));
    VkMemoryAllocateFlagsInfo flags = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO, .flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT};
    VkDeviceMemory mem; NEED(AllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &flags, 256 << 20, 0}, 0, &mem));
    NEED(BindBufferMemory(device, buffer, mem, 0)); NEED(MapMemory(device, mem, 0, VK_WHOLE_SIZE, 0, (void **)&memory));
    address = GetBufferDeviceAddress(device, &(VkBufferDeviceAddressInfo){VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, .buffer = buffer});
    VkCommandPool pool; NEED(CreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT}, 0, &pool));
    VkCommandBuffer cmd; NEED(AllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = pool, .commandBufferCount = 1}, &cmd));
    VkShaderModule shader; NEED(CreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = sizeof(rays), .pCode = rays}, 0, &shader));
    struct { uint64_t scene, rays, results; uint32_t flags, count; } push;
    VkPushConstantRange range = {VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(push)}; VkPipelineLayout layout;
    NEED(CreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .pushConstantRangeCount = 1, .pPushConstantRanges = &range}, 0, &layout));
    VkComputePipelineCreateInfo pci = {VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .stage = {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT, .module = shader, .pName = "main"}, .layout = layout};
    VkPipeline pipeline; NEED(CreateComputePipelines(device, 0, 1, &pci, 0, &pipeline));
    VkQueryPool queries; NEED(CreateQueryPool(device, &(VkQueryPoolCreateInfo){VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO, .queryType = VK_QUERY_TYPE_MICROMAP_SERIALIZATION_SIZE_EXT, .queryCount = 1}, 0, &queries));
#define BEGIN NEED(BeginCommandBuffer(cmd, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}))
#define END NEED(EndCommandBuffer(cmd)); NEED(QueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cmd}, 0)); NEED(QueueWaitIdle(queue))
#define ALL CmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1, &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, 0, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT}, 0, 0, 0, 0)

    // the maps: every level from 0 to 6 with two and four states, their data in reverse order and at odd places
    uint64_t data = take(1 << 20), list = take(MAPS * 12); uint32_t offset = 1; VkMicromapUsageEXT usage[MAPS];
    srand(7); for (int i = 0; i < 1 << 20; i++) memory[data + i] = rand() >> 7;
    struct { VkMicromapTriangleEXT t; uint32_t pad; } *entry = (void *)(memory + list);
    for (int m = MAPS - 1; m >= 0; m--) {
        entry[m].t = (VkMicromapTriangleEXT){offset, m / 2, m % 2 + 1}; usage[m] = (VkMicromapUsageEXT){1, m / 2, m % 2 + 1};
        offset += ((m % 2 + 1 << m / 2 * 2) + 7) / 8 + m % 3;
    }
    VkMicromapBuildInfoEXT build = {VK_STRUCTURE_TYPE_MICROMAP_BUILD_INFO_EXT, .usageCountsCount = MAPS, .pUsageCounts = usage, .data.deviceAddress = address + data, .triangleArray.deviceAddress = address + list, .triangleArrayStride = 12};
    VkMicromapBuildSizesInfoEXT size = {VK_STRUCTURE_TYPE_MICROMAP_BUILD_SIZES_INFO_EXT};
    GetMicromapBuildSizesEXT(device, VK_ACCELERATION_STRUCTURE_BUILD_TYPE_DEVICE_KHR, &build, &size);
    VkMicromapEXT map[3];
    for (int i = 0; i < 3; i++) NEED(CreateMicromapEXT(device, &(VkMicromapCreateInfoEXT){VK_STRUCTURE_TYPE_MICROMAP_CREATE_INFO_EXT, .buffer = buffer, .offset = take(size.micromapSize), .size = size.micromapSize}, 0, &map[i]));
    build.dstMicromap = map[0]; build.scratchData.deviceAddress = address + take(size.buildScratchSize + 1);
    BEGIN; CmdBuildMicromapsEXT(cmd, 1, &build); memset(usage, 0xee, sizeof usage); ALL;
    CmdWriteMicromapsPropertiesEXT(cmd, 1, &map[0], VK_QUERY_TYPE_MICROMAP_SERIALIZATION_SIZE_EXT, queries, 0);
    CmdCopyMicromapEXT(cmd, &(VkCopyMicromapInfoEXT){VK_STRUCTURE_TYPE_COPY_MICROMAP_INFO_EXT, .src = map[0], .dst = map[1], .mode = VK_COPY_MICROMAP_MODE_COMPACT_EXT}); END;
    uint64_t bytes = 0; NEED(GetQueryPoolResults(device, queries, 0, 1, 8, &bytes, 8, VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT));
    uint64_t file = take(bytes + 64); memset(memory + file, 0x5a, bytes + 64);
    BEGIN; CmdCopyMicromapToMemoryEXT(cmd, &(VkCopyMicromapToMemoryInfoEXT){VK_STRUCTURE_TYPE_COPY_MICROMAP_TO_MEMORY_INFO_EXT, .src = map[1], .dst.deviceAddress = address + file, .mode = VK_COPY_MICROMAP_MODE_SERIALIZE_EXT}); ALL;
    CmdCopyMemoryToMicromapEXT(cmd, &(VkCopyMemoryToMicromapInfoEXT){VK_STRUCTURE_TYPE_COPY_MEMORY_TO_MICROMAP_INFO_EXT, .src.deviceAddress = address + file, .dst = map[2], .mode = VK_COPY_MICROMAP_MODE_DESERIALIZE_EXT}); END;
    for (int i = 0; i < 64; i++) if (memory[file + bytes + i] != 0x5a) { puts("MICROMAP_FAIL the size of the stored form is too small"); return 1; }
    VkAccelerationStructureCompatibilityKHR fits; GetDeviceMicromapCompatibilityEXT(device, &(VkMicromapVersionInfoEXT){VK_STRUCTURE_TYPE_MICROMAP_VERSION_INFO_EXT, .pVersionData = memory + file}, &fits);
    printf("size %llu, stored %llu, fits %d\n", (unsigned long long)size.micromapSize, (unsigned long long)bytes, fits == VK_ACCELERATION_STRUCTURE_COMPATIBILITY_COMPATIBLE_KHR);

    // triangles next to each other, a ray through the middle of every part
    uint64_t corners = take(TRIANGLES * 36), where = take(TRIANGLES * 5461 * 16), out = take(TRIANGLES * 5461 * 4), indices = take(256);
    float *c = (float *)(memory + corners), *ray = (float *)(memory + where); uint32_t count = 0;
    for (int t = 0; t < TRIANGLES; t++) { float v[9] = {2 * t, 0, 0, 2 * t + 1, 0, 0, 2 * t, 1, 0}; memcpy(c + 9 * t, v, 36);
        for (int l = 5, n = 1 << 6, a = 0; l == 5; l++) for (; a < n; a++) for (int b = 0; a + b < n; b++) for (int upper = 0; upper < 2 && a + b + upper < n; upper++) {
            float *r = ray + 4 * count++; r[2] = (a + (upper ? 2 : 1) / 3.f) / n; r[3] = (b + (upper ? 2 : 1) / 3.f) / n; r[0] = 2 * t + r[2]; r[1] = r[3]; } }

    unsigned bad = 0, checked = 0, kinds[3] = {0};
    static const VkIndexType types[] = {VK_INDEX_TYPE_UINT32, VK_INDEX_TYPE_UINT16, VK_INDEX_TYPE_UINT8_EXT, VK_INDEX_TYPE_NONE_KHR};
    static const uint32_t ray_flags[] = {0, 0x400, 1, 2, 0x40, 0x80};
    static const uint32_t instance_flags[] = {0, VK_GEOMETRY_INSTANCE_FORCE_OPACITY_MICROMAP_2_STATE_EXT, VK_GEOMETRY_INSTANCE_DISABLE_OPACITY_MICROMAPS_EXT, VK_GEOMETRY_INSTANCE_FORCE_OPAQUE_BIT_KHR, VK_GEOMETRY_INSTANCE_FORCE_NO_OPAQUE_BIT_KHR};
    for (int m = 0; m < 3; m++) for (int ty = 0; ty < 4; ty++) for (int opaque = 0; opaque < 2; opaque++) {
        int number = types[ty] == VK_INDEX_TYPE_NONE_KHR ? MAPS : TRIANGLES; int index[TRIANGLES];
        for (int t = 0; t < TRIANGLES; t++) {
            index[t] = ty == 3 ? t : t >= TRIANGLES - 4 ? -1 - (t - (TRIANGLES - 4)) : (t * 5 + m) % (MAPS - BASE);
            if (ty == 0) ((uint32_t *)(memory + indices))[t * 2] = index[t]; if (ty == 1) ((uint16_t *)(memory + indices))[t] = index[t]; if (ty == 2) (memory + indices)[t] = index[t]; }
        VkMicromapUsageEXT any = {1, 0, 1};
        VkAccelerationStructureTrianglesOpacityMicromapEXT opacity = {VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_TRIANGLES_OPACITY_MICROMAP_EXT, .indexType = types[ty], .indexBuffer.deviceAddress = address + indices, .indexStride = ty == 0 ? 8 : ty == 1 ? 2 : 1, .baseTriangle = ty == 3 ? 0 : BASE, .usageCountsCount = 1, .pUsageCounts = &any, .micromap = map[m]};
        for (int inst = 0; inst < 5; inst++) {
            VkAccelerationStructureKHR as[2]; uint64_t instance_at = take(64);
            for (int level = 0; level < 2; level++) {
                VkAccelerationStructureGeometryKHR g = {VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_KHR, .geometryType = level ? VK_GEOMETRY_TYPE_INSTANCES_KHR : VK_GEOMETRY_TYPE_TRIANGLES_KHR, .flags = opaque && !level ? VK_GEOMETRY_OPAQUE_BIT_KHR : 0};
                VkAccelerationStructureTrianglesOpacityMicromapEXT passed = opacity;
                if (level) g.geometry.instances = (VkAccelerationStructureGeometryInstancesDataKHR){VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_INSTANCES_DATA_KHR, .data.deviceAddress = address + instance_at};
                else g.geometry.triangles = (VkAccelerationStructureGeometryTrianglesDataKHR){VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_GEOMETRY_TRIANGLES_DATA_KHR, &passed, VK_FORMAT_R32G32B32_SFLOAT, .vertexData.deviceAddress = address + corners, .vertexStride = 12, .maxVertex = 3 * TRIANGLES - 1, .indexType = VK_INDEX_TYPE_NONE_KHR};
                VkAccelerationStructureBuildGeometryInfoKHR b = {VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_GEOMETRY_INFO_KHR, .type = level ? VK_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL_KHR : VK_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL_KHR, .geometryCount = 1, .pGeometries = &g};
                VkAccelerationStructureBuildSizesInfoKHR s = {VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR}; uint32_t n = level ? 1 : number;
                GetAccelerationStructureBuildSizesKHR(device, VK_ACCELERATION_STRUCTURE_BUILD_TYPE_DEVICE_KHR, &b, &n, &s);
                NEED(CreateAccelerationStructureKHR(device, &(VkAccelerationStructureCreateInfoKHR){VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_CREATE_INFO_KHR, .buffer = buffer, .offset = take(s.accelerationStructureSize), .size = s.accelerationStructureSize, .type = b.type}, 0, &as[level]));
                b.dstAccelerationStructure = as[level]; b.scratchData.deviceAddress = address + take(s.buildScratchSize + 1);
                VkAccelerationStructureBuildRangeInfoKHR r = {n}; const VkAccelerationStructureBuildRangeInfoKHR *pr = &r;
                BEGIN; CmdBuildAccelerationStructuresKHR(cmd, 1, &b, &pr); memset(&passed, 0xee, sizeof passed); memset(&g, 0xee, sizeof g); END;
                uint64_t at = GetAccelerationStructureDeviceAddressKHR(device, &(VkAccelerationStructureDeviceAddressInfoKHR){VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_DEVICE_ADDRESS_INFO_KHR, .accelerationStructure = as[level]});
                if (level) push.scene = at;
                else *(VkAccelerationStructureInstanceKHR *)(memory + instance_at) = (VkAccelerationStructureInstanceKHR){.transform = {{{1, 0, 0, 0}, {0, 1, 0, 0}, {0, 0, 1, 0}}}, .mask = 255, .flags = instance_flags[inst] | VK_GEOMETRY_INSTANCE_TRIANGLE_FACING_CULL_DISABLE_BIT_KHR, .accelerationStructureReference = at};
            }
            for (int rf = 0; rf < 6; rf++) {
                push.rays = address + where; push.results = address + out; push.flags = ray_flags[rf]; push.count = count;
                memset(memory + out, 0xee, count * 4);
                BEGIN; CmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline); CmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof push, &push); CmdDispatch(cmd, (count + 63) / 64, 1, 1); END;
                for (uint32_t i = 0; i < count; i++) {
                    int t = i / (count / TRIANGLES), is_opaque = opaque, state = -1, forced = instance_flags[inst]; uint32_t want;
                    if (t < number && !(forced & VK_GEOMETRY_INSTANCE_DISABLE_OPACITY_MICROMAPS_EXT)) {
                        if (index[t] < 0) state = -1 - index[t];
                        else { VkMicromapTriangleEXT e = entry[index[t] + (ty == 3 ? 0 : BASE)].t; uint32_t k = curve(ray[4 * i + 2], ray[4 * i + 3], e.subdivisionLevel) * e.format; state = memory[data + e.dataOffset + k / 8] >> k % 8 & (1 << e.format) - 1; }
                        if (forced & VK_GEOMETRY_INSTANCE_FORCE_OPACITY_MICROMAP_2_STATE_EXT || ray_flags[rf] & 0x400) state &= 1;
                        is_opaque = state == 1;
                    }
                    if (forced & VK_GEOMETRY_INSTANCE_FORCE_OPAQUE_BIT_KHR) is_opaque = 1; if (forced & VK_GEOMETRY_INSTANCE_FORCE_NO_OPAQUE_BIT_KHR) is_opaque = 0;
                    if (ray_flags[rf] & 1) is_opaque = 1; if (ray_flags[rf] & 2) is_opaque = 0;
                    want = t >= number || state == 0 || ray_flags[rf] & (is_opaque ? 0x40 : 0x80) ? 0 : (is_opaque ? 1 : 2) + 16 * t;
                    uint32_t is = ((uint32_t *)(memory + out))[i]; checked++; kinds[want & 3]++;
                    if (is != want && bad++ < 12) printf("map %d type %d opaque %d instance %x ray %x: triangle %d at %f %f state %d is %x, expected %x\n", m, ty, opaque, forced, ray_flags[rf], t, ray[4 * i + 2], ray[4 * i + 3], state, is, want);
                }
            }
        }
    }
    for (int i = 0; i < 3; i++) DestroyMicromapEXT(device, map[i], 0);
    printf("%s %u rays, %u wrong; expected: %u nothing, %u opaque, %u asked\n", bad ? "MICROMAP_FAIL" : "MICROMAP_OK", checked, bad, kinds[0], kinds[1], kinds[2]);
    return bad != 0;
}
