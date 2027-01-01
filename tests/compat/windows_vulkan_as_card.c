// SPDX-License-Identifier: MIT
// A Vulkan driver for tests: passes everything on to real.dll beside it, but
// calls its device a graphics card. Some programs of the system leave a driver
// for the processor alone, and this shows what they do with a card (#3105).
//   CC -shared -I VULKAN_HEADERS -o driver.dll windows_vulkan_as_card.c
// With -DLATE_LIBRARY it reads and loads later.dll beside it for each device with extensions,
// as NVIDIA's driver does with nvcuda64.dll. By then the worker of the service is locked in.
// With -DREFUSES='"NAME"' it makes no device that asks for this extension, for device-parts.exe.
// With -DCARD_MEMORY it also uses the card itself, see windows_vulkan_card_memory.h.
// With -DAT_SLOT=n -DAS_VENDOR=v -DAS_DEVICE=d it is the card in slot n of bus 0 with these numbers.
// The desktop only takes a card that it finds again in the computer.
// With -DCARD_KINDS it has the kinds of memory of a large card, see windows_vulkan_card_kinds.h.
#define VK_NO_PROTOTYPES
#include <windows.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <vulkan/vulkan_core.h>

static PFN_vkGetInstanceProcAddr real;
static PFN_vkGetPhysicalDeviceProperties properties;
static PFN_vkGetPhysicalDeviceProperties2 properties2;
static void disguise(VkPhysicalDeviceProperties *p) {
    p->deviceType = VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
#ifdef AT_SLOT
    p->vendorID = AS_VENDOR;
    p->deviceID = AS_DEVICE;
#endif
}
static VKAPI_ATTR void VKAPI_CALL as_card(VkPhysicalDevice device, VkPhysicalDeviceProperties *p) {
    properties(device, p);
    disguise(p);
}
static VKAPI_ATTR void VKAPI_CALL as_card2(VkPhysicalDevice device, VkPhysicalDeviceProperties2 *p) {
    properties2(device, p);
    disguise(&p->properties);
#ifdef AT_SLOT
    for (VkBaseOutStructure *more = p->pNext; more; more = more->pNext) {
        if (more->sType != VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PCI_BUS_INFO_PROPERTIES_EXT) continue;
        VkPhysicalDevicePCIBusInfoPropertiesEXT *pci = (void *)more;
        pci->pciDomain = pci->pciBus = pci->pciFunction = 0;
        pci->pciDevice = AT_SLOT;
    }
#endif
}

#ifdef AT_SLOT
static PFN_vkEnumerateDeviceExtensionProperties extensions;
static VKAPI_ATTR VkResult VKAPI_CALL with_place(VkPhysicalDevice card, const char *layer, uint32_t *count, VkExtensionProperties *out) {
    if (layer) return extensions(card, layer, count, out);
    const uint32_t room = *count;
    if (out && !room) return VK_INCOMPLETE;
    if (out) *count = room - 1;
    VkResult result = extensions(card, layer, count, out);
    if (result < 0) return result;
    if (out) {
        memset(&out[*count], 0, sizeof *out);
        strcpy(out[*count].extensionName, VK_EXT_PCI_BUS_INFO_EXTENSION_NAME);
        out[*count].specVersion = VK_EXT_PCI_BUS_INFO_SPEC_VERSION;
    }
    ++*count;
    return result;
}
// The processor does not know the extension.
static PFN_vkCreateDevice create_plain;
static VKAPI_ATTR VkResult VKAPI_CALL create_without_place(VkPhysicalDevice card, const VkDeviceCreateInfo *info,
                                                           const VkAllocationCallbacks *memory, VkDevice *device) {
    const char *names[512];
    VkDeviceCreateInfo less = *info;
    if (info->enabledExtensionCount > 512) return VK_ERROR_EXTENSION_NOT_PRESENT;
    less.enabledExtensionCount = 0;
    less.ppEnabledExtensionNames = names;
    for (uint32_t i = 0; i < info->enabledExtensionCount; ++i)
        if (strcmp(info->ppEnabledExtensionNames[i], VK_EXT_PCI_BUS_INFO_EXTENSION_NAME))
            names[less.enabledExtensionCount++] = info->ppEnabledExtensionNames[i];
    return create_plain(card, &less, memory, device);
}
#endif

#ifdef LATE_LIBRARY
static char later[MAX_PATH];
static bool opens_with(const char *path, DWORD access, DWORD flags) {
    HANDLE file = CreateFileA(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, flags, NULL);
    if (file != INVALID_HANDLE_VALUE) CloseHandle(file);
    return file != INVALID_HANDLE_VALUE;
}
static bool opens(const char *path, DWORD access) { return opens_with(path, access, 0); }
// In the locked worker everything else stays closed. Other programs have rights of their own.
static void limits(void) {
    char self[MAX_PATH] = "";
    GetModuleFileNameA(NULL, self, sizeof self);
    if (!strstr(self, "graphics-service")) return;
    const bool read = opens(later, GENERIC_READ), write = opens(later, GENERIC_WRITE),
               removes = opens(later, GENERIC_READ | DELETE) || opens_with(later, GENERIC_READ, FILE_FLAG_DELETE_ON_CLOSE),
               other = opens("C:\\anyOS\\System\\Drivers\\nt.running", GENERIC_READ);
    fprintf(stderr, "late limits: read %d, write %d, delete %d, other file %d\n", read, write, removes, other);
}
static PFN_vkCreateDevice create_device;
static VKAPI_ATTR VkResult VKAPI_CALL create_with_library(VkPhysicalDevice card, const VkDeviceCreateInfo *info,
                                                          const VkAllocationCallbacks *memory, VkDevice *device) {
    if (info->enabledExtensionCount) {
        const bool found = GetFileAttributesA(later) != INVALID_FILE_ATTRIBUTES, reads = found && opens(later, GENERIC_READ),
                   loaded = reads && LoadLibraryA(later);
        limits();
        fprintf(stderr, "late library: %s\n", loaded ? "loaded" : reads ? "does not load" : found ? "cannot be read" : "not found");
        if (!loaded) return VK_ERROR_INITIALIZATION_FAILED;
    }
    return create_device(card, info, memory, device);
}
#endif

#ifdef REFUSES
static PFN_vkCreateDevice create_any;
static VKAPI_ATTR VkResult VKAPI_CALL create_without(VkPhysicalDevice card, const VkDeviceCreateInfo *info,
                                                     const VkAllocationCallbacks *memory, VkDevice *device) {
    for (uint32_t i = 0; i < info->enabledExtensionCount; i++)
        if (!strcmp(info->ppEnabledExtensionNames[i], REFUSES)) return VK_ERROR_INITIALIZATION_FAILED;
    return create_any(card, info, memory, device);
}
#endif

#ifdef CARD_MEMORY
#include "windows_vulkan_card_memory.h"
static PFN_vkGetDeviceProcAddr of_device;
static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL of_device_on_card(VkDevice device, const char *name) {
    PFN_vkVoidFunction found = of_device(device, name);
    if (!found || strcmp(name, "vkAllocateMemory")) return found;
    allocate = (PFN_vkAllocateMemory)found;
    return (PFN_vkVoidFunction)allocate_on_card;
}
static BOOL CALLBACK open_once(INIT_ONCE *once, void *unused, void **also) {
    (void)once, (void)unused, (void)also;
    return card_open();
}
#endif

#ifdef CARD_KINDS
#include "windows_vulkan_card_kinds.h"
#endif

__declspec(dllexport) PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
    PFN_vkVoidFunction found = real(instance, name);
    if (!found) return found;
#ifdef CARD_KINDS
    if (!strcmp(name, "vkGetDeviceProcAddr")) {
        device_function = (PFN_vkGetDeviceProcAddr)found;
        return (PFN_vkVoidFunction)device_function_of_kinds;
    }
    PFN_vkVoidFunction front = kinds_for(name, found);
    if (front != found) return front;
#endif
#ifdef CARD_MEMORY
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    if (!InitOnceExecuteOnce(&once, open_once, NULL, NULL)) return NULL;
    if (!strcmp(name, "vkGetDeviceProcAddr")) {
        of_device = (PFN_vkGetDeviceProcAddr)found;
        return (PFN_vkVoidFunction)of_device_on_card;
    }
    if (!strcmp(name, "vkAllocateMemory")) {
        allocate = (PFN_vkAllocateMemory)found;
        return (PFN_vkVoidFunction)allocate_on_card;
    }
#endif
#ifdef AT_SLOT
    if (!strcmp(name, "vkEnumerateDeviceExtensionProperties")) {
        extensions = (PFN_vkEnumerateDeviceExtensionProperties)found;
        return (PFN_vkVoidFunction)with_place;
    }
    if (!strcmp(name, "vkCreateDevice")) {
        create_plain = (PFN_vkCreateDevice)found;
        found = (PFN_vkVoidFunction)create_without_place;
#ifndef LATE_LIBRARY
        return found;
#endif
    }
#endif
#ifdef LATE_LIBRARY
    if (!strcmp(name, "vkCreateDevice")) {
        create_device = (PFN_vkCreateDevice)found;
        return (PFN_vkVoidFunction)create_with_library;
    }
#endif
#ifdef REFUSES
    if (!strcmp(name, "vkCreateDevice")) {
        create_any = (PFN_vkCreateDevice)found;
        return (PFN_vkVoidFunction)create_without;
    }
#endif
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
#ifdef LATE_LIBRARY
    strcpy(name + 1, "later.dll");
    strcpy(later, path);
#endif
    real = module ? (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vk_icdGetInstanceProcAddr") : NULL;
    return real != NULL;
}
