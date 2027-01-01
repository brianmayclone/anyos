// SPDX-License-Identifier: MIT
// The Vulkan test for Windows, with the driver of a card maker and no loader:
//   probe64.exe C:\path\driver.dll [rounds]
//   CC -Dmain=probe -I SHADERS -I VULKAN_HEADERS -c probe.c, then link with this file
// Says each step, so the last line shows how far a driver has come.
#include <windows.h>
#include <stdio.h>
#include <vulkan/vulkan_core.h>

int probe(int count, char **words);
static PFN_vkGetInstanceProcAddr get;
PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
    static int told;
    if (instance && !told) told = 1, puts("PROBE instance made");
    return get(instance, name);
}

int main(int count, char **words) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (count < 2) return puts("PROBE FAIL which driver?"), 2;
    // Its own folder has the other parts of the driver.
    HMODULE module = LoadLibraryExA(words[1], NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (!module) return printf("PROBE FAIL loading the driver (%lu)\n", GetLastError()), 3;
    puts("PROBE driver loaded");
    typedef VkResult (__stdcall *Negotiate)(unsigned *);
    Negotiate negotiate = (Negotiate)(void *)GetProcAddress(module, "vk_icdNegotiateLoaderICDInterfaceVersion");
    unsigned version = 5;
    VkResult result = negotiate ? negotiate(&version) : VK_SUCCESS;
    printf("PROBE driver interface %u, result %d\n", version, result);
    get = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vk_icdGetInstanceProcAddr");
    if (result || !get) return puts("PROBE FAIL no way into the driver"), 4;
    return probe(count - 1, words + 1);
}
