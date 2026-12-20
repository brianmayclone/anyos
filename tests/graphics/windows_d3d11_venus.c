// SPDX-License-Identifier: MIT
// Optional provider, selected by full path only inside this Win64 test.
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include "windows_display_config.h"
static void logcode(const char *s, unsigned v) {
    char b[96];
    unsigned j = 0;
    while (*s)
        b[j++] = *s++;
    for (int i = 28; i >= 0; i -= 4)
        b[j++] = "0123456789abcdef"[(v >> i) & 15];
    b[j++] = '\n';
    DWORD n;
    WriteFile(GetStdHandle(-11), b, j, &n, NULL);
}
void mainCRTStartup(void) {
    unsigned char (*shutdown)(void) =
        (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlDllShutdownInProgress");
    if (!shutdown || shutdown())
        ExitProcess(1);
    // Keep the driver's actual adapter identifiers visible.
    if (!SetEnvironmentVariableW(L"VK_DRIVER_FILES", L"C:\\game\\venus.json") ||
        !SetEnvironmentVariableW(L"DXVK_CONFIG", L"dxgi.hideNvidiaGpu = False"))
        ExitProcess(2);
    HMODULE dxgi = LoadLibraryW(L"C:\\game\\dxgi.dll");
    if (!dxgi) {
        logcode("PROBE error ", GetLastError());
        ExitProcess(10);
    }
    HMODULE d3d = LoadLibraryW(L"C:\\game\\d3d11.dll");
    if (!d3d) {
        logcode("PROBE error ", GetLastError());
        ExitProcess(11);
    }
    const GUID iid = {0x770aae78, 0xf26f, 0x4dba, {0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87}};
    HRESULT (*factory)(REFIID, void **) = (void *)GetProcAddress(dxgi, "CreateDXGIFactory1");
    IDXGIFactory1 *f = NULL;
    if (!factory || factory(&iid, (void **)&f) || !f)
        ExitProcess(12);
    IDXGIAdapter1 *a = NULL;
    if (IDXGIFactory1_EnumAdapters1(f, 0, &a) || !a)
        ExitProcess(13);
    DXGI_ADAPTER_DESC1 desc;
    if (IDXGIAdapter1_GetDesc1(a, &desc))
        ExitProcess(14);
    logcode("PROBE vendor ", desc.VendorId);
    logcode("PROBE device ", desc.DeviceId);
    test_display_config(&desc.AdapterLuid);
    __typeof__(D3D11CreateDevice) *create = (void *)GetProcAddress(d3d, "D3D11CreateDevice");
    if (!create)
        ExitProcess(15);
    D3D_FEATURE_LEVEL level = D3D_FEATURE_LEVEL_11_1, selected = 0;
    ID3D11Device *dev = NULL;
    ID3D11DeviceContext *ctx = NULL;
    HRESULT hr = create((IDXGIAdapter *)a, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0, &level, 1, D3D11_SDK_VERSION,
                        &dev, &selected, &ctx);
    logcode("PROBE CreateDevice ", hr);
    logcode("PROBE feature ", selected);
    if (hr || !dev || !ctx || selected != level)
        ExitProcess(16);
    D3D11_TEXTURE2D_DESC t = {.Width = 32,
                              .Height = 32,
                              .MipLevels = 1,
                              .ArraySize = 1,
                              .Format = DXGI_FORMAT_R8G8B8A8_UNORM,
                              .SampleDesc = {1, 0},
                              .BindFlags = D3D11_BIND_RENDER_TARGET};
    ID3D11Texture2D *gpu = NULL, *read = NULL;
    ID3D11RenderTargetView *view = NULL;
    if (ID3D11Device_CreateTexture2D(dev, &t, NULL, &gpu) || !gpu)
        ExitProcess(17);
    if (ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)gpu, NULL, &view) || !view)
        ExitProcess(18);
    logcode("PROBE target ", 1);
    t.BindFlags = 0;
    t.Usage = D3D11_USAGE_STAGING;
    t.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (ID3D11Device_CreateTexture2D(dev, &t, NULL, &read) || !read)
        ExitProcess(19);
    const float color[] = {0.0f, 0.5f, 1.0f, 1.0f};
    ID3D11DeviceContext_ClearRenderTargetView(ctx, view, color);
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)read, (ID3D11Resource *)gpu);
    logcode("PROBE copy ", 1);
    D3D11_MAPPED_SUBRESOURCE m;
    if (ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)read, 0, D3D11_MAP_READ, 0, &m))
        ExitProcess(20);
    for (unsigned y = 0; y < 32; y++)
        for (unsigned x = 0; x < 32; x++) {
            unsigned px = ((unsigned *)((char *)m.pData + y * m.RowPitch))[x];
            if (px != 0xffff8000 && px != 0xffff7f00) {
                logcode("PROBE bad pixel ", px);
                ExitProcess(21);
            }
        }
    logcode("PROBE pixels ", 1024);
    ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)read, 0);
    ID3D11RenderTargetView_Release(view);
    ID3D11Texture2D_Release(read);
    ID3D11Texture2D_Release(gpu);
    logcode("PROBE release context ", ID3D11DeviceContext_Release(ctx));
    logcode("PROBE release device ", ID3D11Device_Release(dev));
    logcode("PROBE release adapter ", IDXGIAdapter1_Release(a));
    logcode("PROBE release factory ", IDXGIFactory1_Release(f));
    if (shutdown())
        ExitProcess(22);
    ExitProcess(0);
}
