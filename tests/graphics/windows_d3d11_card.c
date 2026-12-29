// SPDX-License-Identifier: MIT
// Which adapter do 64-bit programs find, and does Direct3D 11 draw on it?
// x86_64-w64-mingw32-gcc-posix -Os windows_d3d11_card.c -ld3d11 -ldxgi -o card.exe
// With -DBROKEN_CARD -shared -o wxe-vulkan-card.dll this is a driver whose
// card cannot be used. Beside the program, and with any argument for it, the
// driver takes the place of the real one: Direct3D has to go on with the processor.
#define COBJMACROS
#include <windows.h>
#ifdef BROKEN_CARD
static int __stdcall no(void) { return -3; } // VK_ERROR_INITIALIZATION_FAILED
__declspec(dllexport) void *vk_icdGetInstanceProcAddr(void *instance, const char *name) {
    int (*card)(void) = (void *)GetProcAddress(GetModuleHandleA("wxegdi.dll"), "WxeVulkanCard");
    (void)name;
    return instance || (card && card()) ? (void *)no : NULL;
}
#else
#include <initguid.h>
#include <d3d11.h>
#include <stdio.h>
#define NEED(x) do { HRESULT r_ = (x); if (FAILED(r_)) return printf("D3D11CARD line %d %08lx\n", __LINE__, r_), 1; } while (0)

static int draw(IDXGIAdapter *adapter, const char *which) {
    ID3D11Device *device; ID3D11DeviceContext *context; D3D_FEATURE_LEVEL level;
    LARGE_INTEGER a, b, hz;
    QueryPerformanceFrequency(&hz), QueryPerformanceCounter(&a);
    NEED(D3D11CreateDevice(adapter, adapter ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                           D3D11_SDK_VERSION, &device, &level, &context));
    QueryPerformanceCounter(&b);
    IDXGIDevice *dxgi; IDXGIAdapter *own; DXGI_ADAPTER_DESC desc, wanted;
    NEED(ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&dxgi));
    NEED(IDXGIDevice_GetAdapter(dxgi, &own));
    NEED(IDXGIAdapter_GetDesc(own, &desc));
    if (adapter) {
        NEED(IDXGIAdapter_GetDesc(adapter, &wanted));
        if (memcmp(&wanted.AdapterLuid, &desc.AdapterLuid, sizeof(LUID))) return puts("D3D11CARD other adapter"), 1;
    }
    D3D11_TEXTURE2D_DESC t = {32, 32, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *target, *copy; ID3D11RenderTargetView *view; D3D11_MAPPED_SUBRESOURCE seen;
    NEED(ID3D11Device_CreateTexture2D(device, &t, NULL, &target));
    NEED(ID3D11Device_CreateRenderTargetView(device, (void *)target, NULL, &view));
    t.Usage = D3D11_USAGE_STAGING, t.BindFlags = 0, t.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    NEED(ID3D11Device_CreateTexture2D(device, &t, NULL, &copy));
    const float color[4] = {1, 0, 0.2f, 1};
    ID3D11DeviceContext_ClearRenderTargetView(context, view, color);
    ID3D11DeviceContext_CopyResource(context, (void *)copy, (void *)target);
    NEED(ID3D11DeviceContext_Map(context, (void *)copy, 0, D3D11_MAP_READ, 0, &seen));
    UINT pixel = *(UINT *)seen.pData;
    ID3D11DeviceContext_Unmap(context, (void *)copy, 0);
    printf("D3D11CARD %s: level %x on \"%ls\", pixel %08x, created in %lu ms\n", which, level, desc.Description, pixel,
           (unsigned long)((b.QuadPart - a.QuadPart) * 1000 / hz.QuadPart));
    ID3D11RenderTargetView_Release(view), ID3D11Texture2D_Release(target), ID3D11Texture2D_Release(copy);
    IDXGIAdapter_Release(own), IDXGIDevice_Release(dxgi);
    ID3D11DeviceContext_Release(context), ID3D11Device_Release(device);
    return pixel != 0xff3300ff;
}
int main(int count, char **words) {
    (void)words;
    setvbuf(stdout, NULL, _IONBF, 0);
    LARGE_INTEGER a, b, hz;
    QueryPerformanceFrequency(&hz), QueryPerformanceCounter(&a);
    if (count > 1 && !LoadLibraryA("wxe-vulkan-card.dll")) return puts("D3D11CARD no driver beside the program"), 1;
    IDXGIFactory1 *factory; IDXGIAdapter1 *adapter;
    NEED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory));
    QueryPerformanceCounter(&b);
    printf("D3D11CARD factory in %lu ms\n", (unsigned long)((b.QuadPart - a.QuadPart) * 1000 / hz.QuadPart));
    for (UINT i = 0; !IDXGIFactory1_EnumAdapters1(factory, i, &adapter); i++) {
        DXGI_ADAPTER_DESC1 desc;
        NEED(IDXGIAdapter1_GetDesc1(adapter, &desc));
        printf("D3D11CARD adapter %u \"%ls\" %04x:%04x, %llu MiB, flags %u\n", i, desc.Description, desc.VendorId, desc.DeviceId,
               (unsigned long long)desc.DedicatedVideoMemory >> 20, desc.Flags);
        // Chromium and others refuse a card of a known maker with an old driver.
        LARGE_INTEGER driver;
        NEED(IDXGIAdapter1_CheckInterfaceSupport(adapter, &IID_IDXGIDevice, &driver));
        printf("D3D11CARD driver %u.%u.%u.%u\n", HIWORD(driver.HighPart), LOWORD(driver.HighPart),
               HIWORD(driver.LowPart), LOWORD(driver.LowPart));
        if (desc.VendorId && HIWORD(driver.HighPart) < 32) return puts("D3D11CARD outdated driver"), 1;
        if (draw((IDXGIAdapter *)adapter, "adapter")) return 1;
        IDXGIAdapter1_Release(adapter);
    }
    if (draw(NULL, "default")) return 1;
    puts("D3D11CARD PASS");
    return 0;
}
#endif
