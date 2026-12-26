// SPDX-License-Identifier: MIT
// Direct3D 11 and DXGI for PE32: DXVK on the Vulkan driver of the graphics
// card. The image carries both, they are loaded on first use. Without them, or
// with WXE_D3D11_PROVIDER=builtin, there is no adapter and no device.
#include "runtime.h"
#define CALL __stdcall
u32 __stdcall GetEnvironmentVariableA(const char *, char *, u32);
int __stdcall lstrcmpiA(const char *, const char *);
u32 __stdcall GetFileAttributesA(const char *);
u32 __stdcall LoadLibraryA(const char *);
void *__stdcall GetProcAddress(u32, const char *);
void __stdcall Sleep(u32);
enum { UNSUPPORTED = 0x887a0004u, INVALID_CALL = 0x887a0001u, NO_INTERFACE = 0x80004002u };

static u32 provider(int graphics) {
    static const char *const files[] = {"C:\\Windows\\SysWOW64\\wxe-dxgi.dll", "C:\\Windows\\SysWOW64\\wxe-d3d11.dll"};
    static u32 modules[2], states[2]; // 0 untried, 1 loading, 2 decided
    u32 untried = 0;
    if (__atomic_compare_exchange_n(&states[graphics], &untried, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        char choice[16];
        u32 n = GetEnvironmentVariableA("WXE_D3D11_PROVIDER", choice, sizeof choice);
        if (!(n && n < sizeof choice && !lstrcmpiA(choice, "builtin")) && GetFileAttributesA(files[graphics]) != UINT32_MAX)
            modules[graphics] = LoadLibraryA(files[graphics]);
        __atomic_store_n(&states[graphics], 2, __ATOMIC_RELEASE);
    }
    while (__atomic_load_n(&states[graphics], __ATOMIC_ACQUIRE) != 2)
        Sleep(1);
    return modules[graphics];
}
static void *entry(int graphics, const char *name) {
    u32 module = provider(graphics);
    return module ? (void *)GetProcAddress(module, name) : NULL;
}

// The Vulkan loader calls these without a null check, because the system DLL
// always exists on Windows.
u32 WIN(CreateDXGIFactory2, 12) CreateDXGIFactory2(u32 flags, const void *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    u32(CALL *create)(u32, const void *, void **) = entry(0, "CreateDXGIFactory2");
    return create ? create(flags, iid, out) : UNSUPPORTED;
}
u32 WIN(CreateDXGIFactory1, 8) CreateDXGIFactory1(const void *iid, void **out) {
    return CreateDXGIFactory2(0, iid, out);
}
u32 WIN(CreateDXGIFactory, 8) CreateDXGIFactory(const void *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    u32(CALL *create)(const void *, void **) = entry(0, "CreateDXGIFactory");
    return create ? create(iid, out) : UNSUPPORTED;
}
u32 WIN(DXGIGetDebugInterface1, 12) DXGIGetDebugInterface1(u32 flags, const void *iid, void **out) {
    (void)flags, (void)iid;
    if (out) *out = NULL;
    return NO_INTERFACE; // Only with the tools for developers.
}
u32 WIN(DXGIDeclareAdapterRemovalSupport, 0) DXGIDeclareAdapterRemovalSupport(void) { return 0; }

u32 WIN(D3D11CreateDeviceAndSwapChain, 48)
    D3D11CreateDeviceAndSwapChain(void *adapter, u32 type, u32 software, u32 flags, const u32 *levels, u32 count, u32 sdk,
                                  const void *desc, void **chain, void **device, u32 *level, void **context) {
    if (chain) *chain = NULL;
    if (device) *device = NULL;
    if (context) *context = NULL;
    if (level) *level = 0;
    u32(CALL *create)(void *, u32, u32, u32, const u32 *, u32, u32, const void *, void **, void **, u32 *, void **) =
        entry(1, "D3D11CreateDeviceAndSwapChain");
    return create ? create(adapter, type, software, flags, levels, count, sdk, desc, chain, device, level, context)
                  : UNSUPPORTED;
}
u32 WIN(D3D11CreateDevice, 40)
    D3D11CreateDevice(void *adapter, u32 type, u32 software, u32 flags, const u32 *levels, u32 count, u32 sdk,
                      void **device, u32 *level, void **context) {
    return D3D11CreateDeviceAndSwapChain(adapter, type, software, flags, levels, count, sdk, NULL, NULL, device, level,
                                         context);
}
