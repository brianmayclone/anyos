// SPDX-License-Identifier: MIT
// The system's Direct3D 11 as a program uses it, without shaders: a device of
// the first adapter, a cleared texture read back, and a window that presents.
// i686-w64-mingw32-gcc-posix -Os -msse2 windows_d3d11_system.c -ld3d11 -ldxgi -lgdi32 -o OUT.exe
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#define NEED(x, code) do { HRESULT r_ = (x); if (FAILED(r_)) { printf("D3D11SYS failed %d %08lx\n", code, r_); return code; } } while (0)

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    IDXGIFactory1 *factory;
    IDXGIAdapter1 *adapter;
    DXGI_ADAPTER_DESC1 about;
    NEED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory), 1);
    NEED(IDXGIFactory1_EnumAdapters1(factory, 0, &adapter), 2);
    NEED(IDXGIAdapter1_GetDesc1(adapter, &about), 3);
    printf("D3D11SYS adapter %ls vendor %04x video %u MB\n", about.Description, about.VendorId,
           (unsigned)(about.DedicatedVideoMemory >> 20));
    HWND window = CreateWindowExA(0, "STATIC", "Direct3D 11", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 1024, 768, NULL, NULL, NULL, NULL);
    RECT area;
    GetClientRect(window, &area);
    DXGI_SWAP_CHAIN_DESC want = {.BufferDesc = {area.right, area.bottom, {0, 1}, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 0},
                                 .SampleDesc = {1, 0}, .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT,
                                 .BufferCount = 2, .OutputWindow = window, .Windowed = TRUE};
    const D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0};
    D3D_FEATURE_LEVEL level;
    ID3D11Device *device;
    ID3D11DeviceContext *context;
    IDXGISwapChain *chain;
    NEED(D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, levels, 3, D3D11_SDK_VERSION, &want,
                                       &chain, &device, &level, &context), 4);
    printf("D3D11SYS level %x\n", level);
    D3D11_TEXTURE2D_DESC desc = {256, 256, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *target, *copy, *back;
    ID3D11RenderTargetView *view;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &target), 5);
    desc.Usage = D3D11_USAGE_STAGING, desc.BindFlags = 0, desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &copy), 6);
    NEED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)target, NULL, &view), 7);
    const float blue[] = {0, .2f, 1, 1};
    ID3D11DeviceContext_ClearRenderTargetView(context, view, blue);
    ID3D11DeviceContext_CopyResource(context, (ID3D11Resource *)copy, (ID3D11Resource *)target);
    D3D11_MAPPED_SUBRESOURCE map;
    NEED(ID3D11DeviceContext_Map(context, (ID3D11Resource *)copy, 0, D3D11_MAP_READ, 0, &map), 8);
    for (unsigned i = 0; i < 65536; i++)
        if (((unsigned *)((char *)map.pData + i / 256 * map.RowPitch))[i % 256] != 0xffff3300) {
            printf("D3D11SYS pixel %u differs\n", i);
            return 9;
        }
    ID3D11DeviceContext_Unmap(context, (ID3D11Resource *)copy, 0);
    puts("D3D11SYS read back 65536 pixels");
    NEED(IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back), 10);
    ID3D11RenderTargetView *screen;
    NEED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &screen), 11);
    LARGE_INTEGER a, b, hz;
    QueryPerformanceFrequency(&hz);
    QueryPerformanceCounter(&a);
    for (int i = 0; i < 300; i++) {
        MSG msg;
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&msg);
        const float color[] = {i / 300.f, .5f, 1 - i / 300.f, 1};
        ID3D11DeviceContext_ClearRenderTargetView(context, screen, color);
        NEED(IDXGISwapChain_Present(chain, 0, 0), 12);
    }
    QueryPerformanceCounter(&b);
    printf("D3D11SYS 300 pictures %ldx%ld in %d ms\n", area.right, area.bottom, (int)((b.QuadPart - a.QuadPart) * 1000 / hz.QuadPart));
    Sleep(3000);
    return 0;
}
