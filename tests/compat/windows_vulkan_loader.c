// SPDX-License-Identifier: MIT
// The general Vulkan loader: a program loads vulkan-1.dll, finds a driver
// through the registry and can draw to a window. Exit 0, or the line that failed.
// x86_64-w64-mingw32-gcc -Os -s -static -Wall -Wextra -o vk64.exe windows_vulkan_loader.c -lgdi32
#define VK_USE_PLATFORM_WIN32_KHR
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan.h>
#include <stdio.h>
#define CHECK(c) do { if (!(c)) { printf("VKLOADER line %d, error %lu\n", __LINE__, GetLastError()); return __LINE__; } } while (0)
#define GET(name) PFN_##name name = (PFN_##name)vkGetInstanceProcAddr(instance, #name); CHECK(name)
int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HMODULE loader = LoadLibraryA("vulkan-1.dll");
    CHECK(loader);
    PFN_vkGetInstanceProcAddr vkGetInstanceProcAddr = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(loader, "vkGetInstanceProcAddr");
    CHECK(vkGetInstanceProcAddr && GetProcAddress(loader, "vkCreateInstance") && GetProcAddress(loader, "vkQueuePresentKHR"));
    VkInstance instance = NULL;
    GET(vkCreateInstance);
    static const char *const extensions[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    const VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1};
    const VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app,
                                       .enabledExtensionCount = 2, .ppEnabledExtensionNames = extensions};
    VkResult made = vkCreateInstance(&info, NULL, &instance);
    printf("VKLOADER instance %d\n", made);
    CHECK(!made);
    GET(vkEnumeratePhysicalDevices); GET(vkGetPhysicalDeviceProperties2); GET(vkGetPhysicalDeviceSurfaceSupportKHR);
    GET(vkCreateWin32SurfaceKHR); GET(vkDestroySurfaceKHR); GET(vkDestroyInstance); GET(vkEnumeratePhysicalDeviceGroups);
    VkPhysicalDevice devices[8];
    uint32_t count = 8, groups = 0;
    CHECK(!vkEnumeratePhysicalDevices(instance, &count, devices) && count);
    CHECK(!vkEnumeratePhysicalDeviceGroups(instance, &groups, NULL) && groups);
    HWND window = CreateWindowExA(0, "STATIC", "Vulkan", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL, NULL, NULL, NULL);
    const VkWin32SurfaceCreateInfoKHR place = {.sType = VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR,
                                               .hinstance = GetModuleHandleA(NULL), .hwnd = window};
    VkSurfaceKHR surface = VK_NULL_HANDLE;
    CHECK(window && !vkCreateWin32SurfaceKHR(instance, &place, NULL, &surface) && surface);
    int shown = 0;
    for (uint32_t i = 0; i < count; ++i) {
        VkPhysicalDeviceIDProperties id = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES};
        VkPhysicalDeviceProperties2 about = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2, .pNext = &id};
        vkGetPhysicalDeviceProperties2(devices[i], &about);
        VkBool32 can = 0;
        CHECK(!vkGetPhysicalDeviceSurfaceSupportKHR(devices[i], 0, surface, &can));
        printf("VKLOADER device %u \"%s\" type %d, luid %d, surface %u\n", i, about.properties.deviceName,
               about.properties.deviceType, (int)id.deviceLUIDValid, can);
        shown |= can;
    }
    CHECK(shown);
    vkDestroySurfaceKHR(instance, surface, NULL);
    vkDestroyInstance(instance, NULL);
    return 0;
}
