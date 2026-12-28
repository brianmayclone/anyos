// SPDX-License-Identifier: MIT
// PE32+ diagnostic. Use a fresh WXE process per system ICD and query order.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dxgi.h>
#include <vulkan/vulkan.h>
#include <stdio.h>
#include <string.h>

static int snapshot(const char *phase)
{
    HMODULE dxgi = LoadLibraryA("dxgi.dll");
    HRESULT (WINAPI *make)(REFIID, void **) =
        dxgi ? (void *)GetProcAddress(dxgi, "CreateDXGIFactory1") : NULL;
    IDXGIFactory1 *factory;
    int result = 1;
    if (!make || FAILED(make(&IID_IDXGIFactory1, (void **)&factory)))
        goto done;
    for (unsigned i = 0; ; ++i) {
        IDXGIAdapter1 *adapter;
        DXGI_ADAPTER_DESC1 desc;
        HRESULT hr = IDXGIFactory1_EnumAdapters1(factory, i, &adapter);
        if (hr == DXGI_ERROR_NOT_FOUND) {
            printf("DXGI %s count %u\n", phase, i);
            result = 0;  // An empty DXGI snapshot still permits an ICD query.
            break;
        }
        if (FAILED(hr)) break;
        hr = IDXGIAdapter1_GetDesc1(adapter, &desc);
        IDXGIAdapter1_Release(adapter);
        if (FAILED(hr)) break;
        char name[129];
        unsigned n = 0;
        while (n < 128 && desc.Description[n]) {
            WCHAR c = desc.Description[n];
            name[n++] = c < 128 ? (char)c : '?';
        }
        name[n] = 0;
        printf("DXGI %s %u %04x:%04x flags %u luid %08lx:%08lx %s\n",
               phase, i, desc.VendorId, desc.DeviceId, desc.Flags,
               (unsigned long)desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart, name);
    }
    IDXGIFactory1_Release(factory);
done:
    if (dxgi) FreeLibrary(dxgi);
    return result;
}

static int inventory(PFN_vkGetInstanceProcAddr get, VkInstance instance)
{
    PFN_vkEnumeratePhysicalDevices enumerate = (void *)get(instance, "vkEnumeratePhysicalDevices");
    PFN_vkGetPhysicalDeviceProperties2 properties = (void *)get(instance, "vkGetPhysicalDeviceProperties2");
    VkPhysicalDevice devices[16];
    uint32_t count = 16;
    if (!enumerate || !properties || enumerate(instance, &count, devices) != VK_SUCCESS)
        return 2;  // Reject truncated inventories too.
    printf("VK count %u\n", count);
    for (uint32_t i = 0; i < count; ++i) {
        VkPhysicalDeviceIDProperties id = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES};
        VkPhysicalDeviceProperties2 p = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                                         .pNext = &id};
        properties(devices[i], &p);
        printf("VK %u %04x:%04x type %u %s\n", i, p.properties.vendorID,
               p.properties.deviceID, p.properties.deviceType, p.properties.deviceName);
        if (id.deviceLUIDValid) {
            LUID luid;
            memcpy(&luid, id.deviceLUID, sizeof luid);
            printf("VK %u luid %08lx:%08lx\n", i, (unsigned long)luid.HighPart, luid.LowPart);
        } else {
            printf("VK %u luid invalid\n", i);
        }
    }
    return count ? 0 : 7;
}

int main(int argc, char **argv)
{
    if (argc != 3 || (strcmp(argv[1], "card") && strcmp(argv[1], "cpu")) ||
        (strcmp(argv[2], "dxgi-first") && strcmp(argv[2], "vk-first"))) return 1;

    // Creating a factory can itself probe the card ICD through card_find().
    if (!strcmp(argv[2], "dxgi-first")) {
        int before = snapshot("before");
        printf("DXGI before status %d\n", before);
        if (before) return 8;
    }
    HMODULE dll = LoadLibraryW(!strcmp(argv[1], "card")
        ? L"C:\\Windows\\System32\\wxe-vulkan-card.dll"
        : L"C:\\Windows\\System32\\wxe-vulkan.dll");
    if (!dll) return 3;
    int result = 3;
    PFN_vkGetInstanceProcAddr get = (void *)GetProcAddress(dll, "vk_icdGetInstanceProcAddr");
    if (!get) goto done;
    PFN_vkCreateInstance create = (void *)get(NULL, "vkCreateInstance");
    if (!create) {
        printf("VK %s ICD returned NULL for vkCreateInstance\n", argv[1]);
        result = 9;
        goto done;
    }
    VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app};
    VkInstance instance;
    VkResult vr = create(&info, NULL, &instance);
    printf("VK %s create %d\n", argv[1], vr);
    result = 4;
    if (vr != VK_SUCCESS) goto done;
    PFN_vkDestroyInstance destroy = (void *)get(instance, "vkDestroyInstance");
    if (!destroy) return 5; // No safe unload with a live instance.
    result = inventory(get, instance);
    int after = snapshot("after");
    printf("VK inventory status %d DXGI after status %d\n", result, after);
    if (!result && after) result = 6;
    destroy(instance, NULL);
done:
    FreeLibrary(dll);
    if (!result) puts("INVENTORY COMPLETE");
    return result;
}
