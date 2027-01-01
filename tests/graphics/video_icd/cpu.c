// SPDX-License-Identifier: MIT
// Test-only Win64 ICD. Expose one CPU with the exact IDs requested by the
// guest. Never expose a decoder or call an installed graphics driver.
#include <windows.h>
#include <string.h>
#include "venus-protocol/vulkan.h"

static int negotiated, inspected;
static char instance, cpu;

__declspec(dllexport) VkResult VKAPI_CALL vk_icdNegotiateLoaderICDInterfaceVersion(uint32_t *version)
{
    if (!version || *version < 5)
        return VK_ERROR_INCOMPATIBLE_DRIVER;
    *version = 5;
    negotiated = 1;
    return VK_SUCCESS;
}

static VkResult VKAPI_CALL create(const VkInstanceCreateInfo *info,
                                 const VkAllocationCallbacks *allocator, VkInstance *out)
{
    (void)allocator;
    if (!negotiated || !info->pApplicationInfo || info->pApplicationInfo->apiVersion < VK_API_VERSION_1_3)
        return VK_ERROR_INCOMPATIBLE_DRIVER;
    *out = (VkInstance)&instance;
    return VK_SUCCESS;
}

static VkResult VKAPI_CALL enumerate(VkInstance owner, uint32_t *count, VkPhysicalDevice *devices)
{
    if (owner != (VkInstance)&instance)
        return VK_ERROR_INITIALIZATION_FAILED;
    if (devices) {
        if (!*count)
            return VK_INCOMPLETE;
        devices[0] = (VkPhysicalDevice)&cpu;
    }
    *count = 1;
    return VK_SUCCESS;
}

static void VKAPI_CALL properties(VkPhysicalDevice device, VkPhysicalDeviceProperties *out)
{
    memset(out, 0, sizeof *out);
    out->vendorID = 0x1234;
    out->deviceID = 0x5678;
    out->apiVersion = VK_API_VERSION_1_3;
    out->deviceType = VK_PHYSICAL_DEVICE_TYPE_CPU;
    inspected = device == (VkPhysicalDevice)&cpu;
}

static void VKAPI_CALL destroy(VkInstance owner, const VkAllocationCallbacks *allocator)
{
    (void)allocator;
    if (inspected && owner == (VkInstance)&instance) {
        static const char message[] = "VIDEO fixture CPU inspected and instance destroyed\n";
        DWORD written;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), message, sizeof message - 1, &written, NULL);
    }
}

__declspec(dllexport) PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance owner, const char *name)
{
    if (!owner && !strcmp(name, "vkCreateInstance"))
        return (PFN_vkVoidFunction)create;
    if (owner != (VkInstance)&instance)
        return NULL;
    if (!strcmp(name, "vkEnumeratePhysicalDevices"))
        return (PFN_vkVoidFunction)enumerate;
    if (!strcmp(name, "vkGetPhysicalDeviceProperties"))
        return (PFN_vkVoidFunction)properties;
    if (!strcmp(name, "vkDestroyInstance"))
        return (PFN_vkVoidFunction)destroy;
    return NULL;
}
