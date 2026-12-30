// SPDX-License-Identifier: MIT
// Direct3D 9 of 64-bit programs on a graphics card with Vulkan. The image
// carries DXVK for it. Without a card, or when DXVK finds none it can use,
// programs get the device in d3d9.c, which knows no shaders.
#include "d3d11/card.h"

__declspec(dllimport) uintptr_t LoadLibraryW(const uint16_t *);
__declspec(dllimport) uintptr_t GetModuleHandleW(const uint16_t *);
__declspec(dllimport) void *GetProcAddress(uintptr_t, const char *);
__declspec(dllimport) unsigned GetEnvironmentVariableW(const uint16_t *, uint16_t *, unsigned);

enum { FACTORY_RELEASE = 2, ADAPTER_COUNT = 4 };

static int asked_for_builtin(void) {
    static const uint16_t builtin[] = u"builtin";
    uint16_t value[8];
    return GetEnvironmentVariableW(u"WXE_D3D9_PROVIDER", value, 8) == 7 && !__builtin_memcmp(value, builtin, sizeof builtin);
}
// WPF draws its windows with Direct3D 9 when it finds shaders, otherwise by
// itself. Its way of sharing pictures with the screen needs more than this.
static int called_by_wpf(void) {
    return GetModuleHandleW(u"wpfgfx_cor3.dll") || GetModuleHandleW(u"wpfgfx_v0400.dll");
}
void *d3d9_card(unsigned sdk) {
    if (!WxeVulkanCard() || asked_for_builtin() || called_by_wpf()) return NULL;
    uintptr_t module = LoadLibraryW(u"C:\\Windows\\System32\\wxe-d3d9.dll");
    Object *(*create)(unsigned) = module ? GetProcAddress(module, "Direct3DCreate9") : NULL;
    Object *factory = create ? create(sdk) : NULL;
    if (!factory) return NULL;
    if (((unsigned (*)(Object *))factory->methods[ADAPTER_COUNT])(factory)) return factory;
    ((unsigned (*)(Object *))factory->methods[FACTORY_RELEASE])(factory);
    return NULL;
}
