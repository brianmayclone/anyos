// c++ -std=c++20 -I"$MESA/include" -ffunction-sections -fdata-sections -Wl,--gc-sections tests/graphics/mxe_metal_device.cpp system/mxe/metal/device.cpp -o device-test
// Run once per mode: device() caches its first result for the process.
#include "../../system/mxe/metal/device.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

namespace {
enum Mode { Venus, Missing, Features, Cpu, Refused, Unavailable, None, CpuFirst, GpuFirst, WeakFirst, Growing };
Mode mode;
bool local;
std::string trace;
int handles[2][5];
template<class T> T handle(int i) { return reinterpret_cast<T>(&handles[local][i]); }
bool pairMode() { return mode == CpuFirst || mode == GpuFirst || mode == WeakFirst || mode == Growing; }
VkPhysicalDevice expectedPhysical() {
    return handle<VkPhysicalDevice>(!local && (mode == CpuFirst || mode == WeakFirst || mode == Growing) ? 4 : 1);
}

void require(bool ok, const char *what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL %s (trace %s)\n", what, trace.c_str());
        std::exit(1);
    }
}

VkResult createInstance(const VkInstanceCreateInfo *, const VkAllocationCallbacks *, VkInstance *out) {
    trace += 'I';
    *out = handle<VkInstance>(0);
    return VK_SUCCESS;
}
void destroyInstance(VkInstance instance, const VkAllocationCallbacks *) {
    require(instance == handle<VkInstance>(0), "wrong instance");
    trace += 'i';
}
VkResult enumerate(VkInstance instance, uint32_t *count, VkPhysicalDevice *out) {
    require(instance == handle<VkInstance>(0), "wrong enumeration instance");
    uint32_t total = !local && pairMode() ? 2 : 1;
    // A second device appears between the first count and the first fill.
    static bool counted;
    if (!out) {
        *count = mode == Growing && !counted ? 1 : total;
        counted = true;
        return VK_SUCCESS;
    }
    if (*count > total) *count = total;
    if (*count) out[0] = handle<VkPhysicalDevice>(1);
    if (*count > 1) out[1] = handle<VkPhysicalDevice>(4);
    return *count < total ? VK_INCOMPLETE : VK_SUCCESS;
}
void properties(VkPhysicalDevice physical, VkPhysicalDeviceProperties *out) {
    *out = {};
    out->apiVersion = VK_API_VERSION_1_3;
    bool cpu = local || mode == Cpu || ((mode == CpuFirst || mode == Growing) && physical == handle<VkPhysicalDevice>(1))
               || (mode == GpuFirst && physical == handle<VkPhysicalDevice>(4));
    out->deviceType = cpu ? VK_PHYSICAL_DEVICE_TYPE_CPU : VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
    std::strcpy(out->deviceName, local ? "Local" : "Venus");
}
void memory(VkPhysicalDevice, VkPhysicalDeviceMemoryProperties *out) { *out = {}; }
void families(VkPhysicalDevice, uint32_t *count, VkQueueFamilyProperties *out) {
    *count = 1;
    if (out) {
        *out = {};
        out->queueFlags = VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT;
        out->queueCount = 1;
    }
}
VkResult extensions(VkPhysicalDevice, const char *, uint32_t *count, VkExtensionProperties *) {
    *count = 0;
    return VK_SUCCESS;
}
void features(VkPhysicalDevice physical, VkPhysicalDeviceFeatures2 *out) {
    auto *v11 = static_cast<VkPhysicalDeviceVulkan11Features *>(out->pNext);
    auto *v12 = static_cast<VkPhysicalDeviceVulkan12Features *>(v11->pNext);
    auto *v13 = static_cast<VkPhysicalDeviceVulkan13Features *>(v12->pNext);
    out->features.shaderInt64 = v11->shaderDrawParameters = VK_TRUE;
    v12->shaderFloat16 = v12->shaderInt8 = v12->descriptorBindingPartiallyBound = VK_TRUE;
    v12->bufferDeviceAddress = local || (mode != Features && !(mode == WeakFirst && physical == handle<VkPhysicalDevice>(1)));
    v13->dynamicRendering = VK_TRUE;
}
VkResult createDevice(VkPhysicalDevice physical, const VkDeviceCreateInfo *, const VkAllocationCallbacks *, VkDevice *out) {
    require(physical == expectedPhysical(), "wrong physical device at creation");
    trace += 'D';
    // A failed call does not leave a usable handle in its output parameter.
    *out = handle<VkDevice>(2);
    return !local && mode == Refused ? VK_ERROR_INITIALIZATION_FAILED : VK_SUCCESS;
}
void destroyDevice(VkDevice device, const VkAllocationCallbacks *) {
    require(device == handle<VkDevice>(2), "wrong device");
    trace += 'd';
}
void queue(VkDevice, uint32_t, uint32_t, VkQueue *out) { *out = handle<VkQueue>(3); }
void unused() { require(false, "unexpected Vulkan call"); }

PFN_vkVoidFunction lookup(bool fallback, const char *name) {
    local = fallback;
    if (!std::strcmp(name, "vkCreateInstance")) trace += local ? 'L' : 'V';
    if (mode == None || (!local && mode == Unavailable)) return nullptr;
    if (!local && mode == Missing && !std::strcmp(name, "vkCmdDraw")) return nullptr;
#define ENTRY(n, f) if (!std::strcmp(name, "vk" #n)) return reinterpret_cast<PFN_vkVoidFunction>(static_cast<PFN_vk##n>(f))
    ENTRY(CreateInstance, createInstance);
    ENTRY(DestroyInstance, destroyInstance);
    ENTRY(EnumeratePhysicalDevices, enumerate);
    ENTRY(GetPhysicalDeviceFeatures2, features);
    ENTRY(GetPhysicalDeviceProperties, properties);
    ENTRY(GetPhysicalDeviceMemoryProperties, memory);
    ENTRY(GetPhysicalDeviceQueueFamilyProperties, families);
    ENTRY(EnumerateDeviceExtensionProperties, extensions);
    ENTRY(CreateDevice, createDevice);
    ENTRY(DestroyDevice, destroyDevice);
    ENTRY(GetDeviceQueue, queue);
#undef ENTRY
#define PRESENT(n) if (!std::strcmp(name, "vk" #n)) return unused;
    MXE_VULKAN(PRESENT)
#undef PRESENT
    return nullptr;
}
}

extern "C" PFN_vkVoidFunction mxe_venus_proc(VkInstance, const char *name) { return lookup(false, name); }
extern "C" PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *name) { return lookup(true, name); }

int main(int argc, char **argv) {
    // V/L: probe Venus/local. I/D: create instance/device. i/d: destroy them.
    const struct { const char *name; Mode mode; const char *expected; } cases[] = {
        {"venus", Venus, "VID"}, {"cpu", Cpu, "VIiLID"}, {"missing", Missing, "VIDdiLID"},
        {"cpu-first", CpuFirst, "VID"}, {"gpu-first", GpuFirst, "VID"}, {"weak-first", WeakFirst, "VID"},
        {"growing", Growing, "VID"},
        {"features", Features, "VIiLID"}, {"refused", Refused, "VIDiLID"},
        {"unavailable", Unavailable, "VLID"}, {"none", None, "VL"}
    };
    for (auto test : cases) if (argc == 2 && !std::strcmp(argv[1], test.name)) {
        unsetenv("MXE_METAL_CARD");
        mode = test.mode;
        auto *d = metal::device();
        require(d == metal::device(), "device cache");
        require(trace == test.expected, test.expected);
        require((d == nullptr) == (mode == None), "availability");
        if (d) {
            bool venus = mode == Venus || pairMode();
            require(d->card == venus, "card selection");
            require(d->driver == (venus ? mxe_venus_proc : vk_icdGetInstanceProcAddr), "driver");
            require(d->physical == expectedPhysical(), "cached physical device");
            require(d->queue == handle<VkQueue>(3), "queue");
        }
        std::printf("PASS %s %s\n", test.name, trace.c_str());
        return 0;
    }
    std::fprintf(stderr, "expected venus, cpu, cpu-first, gpu-first, weak-first, growing, missing, features, refused, unavailable or none\n");
    return 2;
}
