// SPDX-License-Identifier: MIT
// The search of device-parts.exe, with a driver made for the test.
//   cc -fno-strict-aliasing -Wall -Wextra -I VULKAN_HEADERS test_device_search.c -o test && ./test
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#define VK_NO_PROTOTYPES
#include "device_request.h"

typedef struct { int count, asked, most, first, second, other; } Driver;
// Fails with -3 if both parts are there, with -7 if `other` is there without the one before it.
static int answer(void *data, const bool *with) {
    Driver *d = data;
    d->asked++;
    if (d->other && with[d->other] && !with[d->other - 1]) return -7;
    return with[d->first] && with[d->second] ? -3 : 0;
}
static bool left(void *data) {
    Driver *d = data;
    return d->asked < d->most;
}

// A driver that refuses ray tracing together with one function of Vulkan 1.2, and mesh shaders without
// the extension behind them in the list. It looks at what it really gets, not at the parts.
static VkPhysicalDeviceVulkan12Features v12;
static VkPhysicalDeviceRayQueryFeaturesKHR rays;
static VkPhysicalDeviceMeshShaderFeaturesEXT mesh;
static VkPhysicalDeviceShaderDrawParametersFeatures draw; // belongs to no extension in the list
static int living, seen_draw;
static bool time_left(void *data) { return (void)data, true; }
static void asked(int request, int with, int answer) { assert(request > 0 && with <= count && answer <= 0); }
static VKAPI_ATTR void VKAPI_CALL no_more(VkDevice device, const VkAllocationCallbacks *memory) { (void)device, (void)memory, living--; }
static VKAPI_ATTR VkResult VKAPI_CALL driver(VkPhysicalDevice card, const VkDeviceCreateInfo *info, const VkAllocationCallbacks *memory, VkDevice *device) {
    (void)card, (void)memory;
    bool ray = false, meshes = false, rate = false, ray_s = false, mesh_s = false, address = false;
    for (uint32_t i = 0; i < info->enabledExtensionCount; i++) {
        ray |= !strcmp(info->ppEnabledExtensionNames[i], "VK_KHR_ray_query");
        meshes |= !strcmp(info->ppEnabledExtensionNames[i], "VK_EXT_mesh_shader");
        rate |= !strcmp(info->ppEnabledExtensionNames[i], "VK_KHR_fragment_shading_rate");
    }
    for (const VkBaseInStructure *s = info->pNext; s; s = s->pNext) {
        ray_s |= s == (void *)&rays, mesh_s |= s == (void *)&mesh, seen_draw += s == (void *)&draw;
        if (s == (void *)&v12) address = v12.bufferDeviceAddress;
    }
    assert(ray == ray_s && meshes == mesh_s && info->queueCreateInfoCount >= 1 && info->pEnabledFeatures);
    if (ray && address) return VK_ERROR_INITIALIZATION_FAILED;
    if (meshes && !rate) return VK_ERROR_FEATURE_NOT_PRESENT;
    *device = (VkDevice)(size_t)8, living++;
    return VK_SUCCESS;
}
static void whole_request(void) {
    const char *const names[] = {"VK_KHR_push_descriptor", "VK_EXT_mesh_shader", "VK_KHR_ray_query", "VK_KHR_fragment_shading_rate"};
    v12 = (VkPhysicalDeviceVulkan12Features){.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, .pNext = &rays, .drawIndirectCount = 1, .bufferDeviceAddress = 1, .subgroupBroadcastDynamicId = 1};
    rays = (VkPhysicalDeviceRayQueryFeaturesKHR){VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR, &draw, 1};
    draw = (VkPhysicalDeviceShaderDrawParametersFeatures){VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DRAW_PARAMETERS_FEATURES, &mesh, 1};
    mesh = (VkPhysicalDeviceMeshShaderFeaturesEXT){.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MESH_SHADER_FEATURES_EXT, .meshShader = 1};
    const float one[2] = {1, 1};
    const VkDeviceQueueCreateInfo queues[2] = {{.queueFamilyIndex = 0, .queueCount = 2, .pQueuePriorities = one}, {.queueFamilyIndex = 1, .queueCount = 1, .pQueuePriorities = one}};
    const VkPhysicalDeviceFeatures features = {.robustBufferAccess = 1, .shaderInt64 = 1};
    const VkDeviceCreateInfo info = {.pNext = &v12, .queueCreateInfoCount = 2, .pQueueCreateInfos = queues, .enabledExtensionCount = 4, .ppEnabledExtensionNames = names, .pEnabledFeatures = &features};
    const VkPhysicalDeviceVulkan12Features before = v12;
    static Request r;
    r.info = &info, r.features = features, real_create = driver, destroy = no_more;
    take_apart(&r);
    assert(count == 4 + 3 + 1 + 2 + 1); // extensions, functions of 1.2, draw, functions of 1.0, queues
    bool all[MOST_PARTS] = {0}, guilty[MOST_PARTS], works[MOST_PARTS] = {0};
    for (int i = 0; i < count; i++) all[i] = true;
    assert(make(&r, all) == -3 && seen_draw == 1);
    memcpy(guilty, all, sizeof guilty);
    const Search s = {count, -3, make, time_left, &r};
    assert(smallest(&s, guilty));
    int left = 0;
    for (int i = 0; i < count; i++)
        if (guilty[i]) left++, assert(!strcmp(name_of(&parts[i]), "VK_KHR_ray_query") || !strcmp(name_of(&parts[i]), "Vulkan 1.2, function 39"));
    assert(left == 2);
    assert(!make(&r, works));
    for (bool more = true; more;) {
        bool old[MOST_PARTS];
        memcpy(old, works, sizeof old), grow(&r, works, all, 0, count), more = memcmp(old, works, sizeof old);
    }
    int refused = 0; // exactly one of the two that do not go together
    for (int i = 0; i < count; i++)
        if (!works[i]) refused++, assert(i == 2 || parts[i].field == &v12.bufferDeviceAddress);
    assert(refused == 1 && !living);
    assert(!memcmp(&before, &v12, sizeof v12) && rays.pNext == &draw && draw.pNext == &mesh && !mesh.pNext);
}

int main(void) {
    whole_request();
    int longest = 0;
    for (int count = 1; count <= 140; count += 7)
        for (int a = 0; a < count; a++)
            for (int b = a; b < count; b += 5)
                for (int other = 0; other < count; other += 23) {
                    Driver d = {count, 0, 100000, a, b, other};
                    Search s = {count, -3, answer, left, &d};
                    bool with[MOST_PARTS] = {0};
                    for (int i = 0; i < count; i++) with[i] = true;
                    assert(smallest(&s, with));
                    assert(answer(&d, with) == -3 && with[a] && with[b]);
                    for (int i = 0; i < count; i++) // none of them is too many
                        if (with[i]) {
                            with[i] = false;
                            assert(answer(&d, with) != -3);
                            with[i] = true;
                        }
                    if (d.asked > longest) longest = d.asked;
                }
    Driver d = {140, 0, 3, 7, 90, 0}; // the time ends: what is left still fails
    Search s = {140, -3, answer, left, &d};
    bool with[MOST_PARTS] = {0};
    for (int i = 0; i < 140; i++) with[i] = true;
    assert(!smallest(&s, with) && d.asked == 3 && with[7] && with[90]);
    printf("PASS, at most %d requests\n", longest);
    return 0;
}
