// SPDX-License-Identifier: MIT
/* many_threads.c as a Win64 program, with the driver that
 * scripts/wxe-mesa/build-venus.sh builds. Put both into one folder of drive C
 * of a guest with Venus, then "wxe run c:/rings/threads.exe 200":
 *
 * x86_64-w64-mingw32-gcc-posix -O2 -static -I MESA/include -I SHADERS \
 *   tests/graphics/windows_many_threads.c -o threads.exe */
#include <process.h>
#include <windows.h>
#define SIGKILL SIGTERM
#include "many_threads.c"

PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
  static PFN_vkGetInstanceProcAddr get;
  if (!get) {
    HMODULE driver = LoadLibraryA("libvulkan_virtio.dll");
    get = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(driver, "vk_icdGetInstanceProcAddr");
    if (!get) fail("libvulkan_virtio.dll", GetLastError());
    /* As the loader does it. Without this call the driver assumes an old loader. */
    VkResult (*negotiate)(uint32_t *) = (void *)GetProcAddress(driver, "vk_icdNegotiateLoaderICDInterfaceVersion");
    uint32_t version = 5;
    if (!negotiate || negotiate(&version)) fail("loader interface", version);
  }
  return get(instance, name);
}
