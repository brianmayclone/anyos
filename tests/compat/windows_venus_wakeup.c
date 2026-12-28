// SPDX-License-Identifier: MIT
// The renderer sleeps after one millisecond without a command. A command sent
// in that moment must still be answered. The pauses sweep over the deadline.
// Arguments: seconds to run (60). Exits with 0, 99 when an answer never came,
// or a line number.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <vulkan/vulkan.h>
#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
#define LOAD(name) PFN_##name name = (PFN_##name)get(instance, #name); CHECK(name)
static volatile LONG rounds;
static DWORD WINAPI watch(void *unused) {
    (void)unused;
    for (LONG last = -1;;) {
        Sleep(5000);
        LONG now = rounds;
        if (now == last) {
            printf("WAKEUP lost after %ld commands\n", now);
            fflush(stdout);
            TerminateProcess(GetCurrentProcess(), 99);
        }
        last = now;
    }
    return 0;
}
int main(int argc, char **argv) {
    LONGLONG seconds = argc > 1 ? atoi(argv[1]) : 60;
    // WXE installs Venus under different names. The other System32
    // provider is lavapipe and has no Venus ring to wake.
#ifdef _WIN64
    HMODULE dll = LoadLibraryW(L"C:\\Windows\\System32\\wxe-vulkan-card.dll");
#else
    HMODULE dll = LoadLibraryW(L"C:\\Windows\\SysWOW64\\wxe-vulkan.dll");
#endif
    CHECK(dll);
    PFN_vkGetInstanceProcAddr get = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(dll, "vk_icdGetInstanceProcAddr");
    CHECK(get);
    PFN_vkCreateInstance create = (PFN_vkCreateInstance)get(NULL, "vkCreateInstance");
    CHECK(create);
    VkInstance instance;
    VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    CHECK(create(&info, NULL, &instance) == VK_SUCCESS);
    LOAD(vkEnumeratePhysicalDevices);
    LOAD(vkGetPhysicalDeviceProperties);
    LOAD(vkCreateDevice);
    LOAD(vkCreatePipelineCache);
    LOAD(vkGetPipelineCacheData);
    VkPhysicalDevice gpu;
    uint32_t n = 1;
    CHECK(vkEnumeratePhysicalDevices(instance, &n, &gpu) >= 0 && n);
    VkPhysicalDeviceProperties p;
    vkGetPhysicalDeviceProperties(gpu, &p);
    printf("WAKEUP on %s\n", p.deviceName);
    fflush(stdout);
    float priority = 1;
    VkDeviceQueueCreateInfo queue = {.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1, .pQueuePriorities = &priority};
    VkDeviceCreateInfo device_info = {.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1, .pQueueCreateInfos = &queue};
    VkDevice device;
    CHECK(vkCreateDevice(gpu, &device_info, NULL, &device) == VK_SUCCESS);
    VkPipelineCacheCreateInfo cache_info = {.sType = VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO};
    VkPipelineCache cache;
    CHECK(vkCreatePipelineCache(device, &cache_info, NULL, &cache) == VK_SUCCESS);
    CHECK(CreateThread(NULL, 0, watch, NULL, 0, NULL));
    LARGE_INTEGER hz, start, now;
    QueryPerformanceFrequency(&hz);
    QueryPerformanceCounter(&start);
    unsigned random = 1;
    do {
        size_t size = 0;
        CHECK(vkGetPipelineCacheData(device, cache, &size, NULL) == VK_SUCCESS);
        InterlockedIncrement(&rounds);
        random = random * 1103515245 + 12345;
        // 0.80 to 1.10 ms, in steps far below a microsecond.
        LONGLONG pause = hz.QuadPart / 1000 * (8000 + (random >> 8) % 3000) / 10000;
        LARGE_INTEGER from;
        QueryPerformanceCounter(&from);
        do QueryPerformanceCounter(&now);
        while (now.QuadPart - from.QuadPart < pause);
    } while (now.QuadPart - start.QuadPart < seconds * hz.QuadPart);
    printf("WAKEUP answered %ld commands\n", rounds);
    return 0;
}
