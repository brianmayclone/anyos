// SPDX-License-Identifier: MIT
// A Vulkan driver for tests: passes everything on to real.dll beside it, but
// calls its device a graphics card. Some programs of the system leave a driver
// for the processor alone, and this shows what they do with a card (#3105).
//   CC -shared -I VULKAN_HEADERS -o driver.dll windows_vulkan_as_card.c
#define VK_NO_PROTOTYPES
#include <windows.h>
#include <string.h>
#include <vulkan/vulkan_core.h>

static PFN_vkGetInstanceProcAddr real;
static PFN_vkGetPhysicalDeviceProperties properties;
static PFN_vkGetPhysicalDeviceProperties2 properties2;
static VKAPI_ATTR void VKAPI_CALL as_card(VkPhysicalDevice device, VkPhysicalDeviceProperties *p) {
    properties(device, p);
    p->deviceType = VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
}
static VKAPI_ATTR void VKAPI_CALL as_card2(VkPhysicalDevice device, VkPhysicalDeviceProperties2 *p) {
    properties2(device, p);
    p->properties.deviceType = VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
}

__declspec(dllexport) PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
    PFN_vkVoidFunction found = real(instance, name);
    if (!found) return found;
    if (!strcmp(name, "vkGetInstanceProcAddr")) return (PFN_vkVoidFunction)vk_icdGetInstanceProcAddr;
    if (!strcmp(name, "vkGetPhysicalDeviceProperties")) {
        properties = (PFN_vkGetPhysicalDeviceProperties)found;
        return (PFN_vkVoidFunction)as_card;
    }
    if (!strcmp(name, "vkGetPhysicalDeviceProperties2") || !strcmp(name, "vkGetPhysicalDeviceProperties2KHR")) {
        properties2 = (PFN_vkGetPhysicalDeviceProperties2)found;
        return (PFN_vkVoidFunction)as_card2;
    }
    return found;
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void *unused) {
    (void)unused;
    if (why != DLL_PROCESS_ATTACH) return TRUE;
    char path[MAX_PATH];
    DWORD length = GetModuleFileNameA(self, path, sizeof path);
    char *name = length && length < sizeof path ? strrchr(path, '\\') : NULL;
    if (!name || name + 10 > path + sizeof path) return FALSE;
    strcpy(name + 1, "real.dll");
    HMODULE module = LoadLibraryA(path);
    real = module ? (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vk_icdGetInstanceProcAddr") : NULL;
    return real != NULL;
}
