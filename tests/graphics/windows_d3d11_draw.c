// SPDX-License-Identifier: MIT
// Draws textured, blended rectangles with real shaders through Direct3D 11,
// checks the pixels of a texture and of a window, and prints the times.
// Without an argument it uses the d3d11.dll of the system, with "game" the
// libraries in C:\game.
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include "windows_d3d11_draw.h"

enum { SIDE = 64 };
static void put(const char *text, unsigned value) {
    char line[96];
    unsigned n = 0, digits = 1;
    while (*text) line[n++] = *text++;
    for (unsigned v = value; v >= 10; v /= 10) digits++;
    for (unsigned i = digits; i--; value /= 10) line[n + i] = (char)('0' + value % 10);
    n += digits;
    line[n++] = '\n';
    DWORD done;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &done, NULL);
}
static void need(int good, unsigned code) {
    if (good) return;
    put("D3D11DRAW failed ", code);
    ExitProcess(code);
}
static int near_to(unsigned pixel, unsigned expected) {
    for (unsigned s = 0; s < 32; s += 8) {
        int d = (int)(pixel >> s & 255) - (int)(expected >> s & 255);
        if (d < -2 || d > 2) return 0;
    }
    return 1;
}
static LONGLONG ticks(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}
static unsigned micros(LONGLONG since) {
    LARGE_INTEGER f;
    QueryPerformanceFrequency(&f);
    return (unsigned)((ticks() - since) * 1000000 / f.QuadPart);
}
static LRESULT CALLBACK procedure(HWND w, UINT m, WPARAM a, LPARAM b) {
    return DefWindowProcW(w, m, a, b);
}

static ID3D11Device *dev;
static ID3D11DeviceContext *ctx;
static ID3D11Buffer *place;

// A rectangle in clip space, and the color its texture is multiplied with.
static void rectangle(float x, float y, float w, float h, float r, float g, float b, float a) {
    const float values[8] = {x, y, w, h, r, g, b, a};
    ID3D11DeviceContext_UpdateSubresource(ctx, (ID3D11Resource *)place, 0, NULL, values, 0, 0);
    ID3D11DeviceContext_Draw(ctx, 6, 0);
}
static void scene(ID3D11RenderTargetView *view, unsigned width, unsigned height) {
    const float gray[4] = {0.2f, 0.2f, 0.2f, 1.0f};
    const D3D11_VIEWPORT port = {0, 0, (float)width, (float)height, 0, 1};
    ID3D11DeviceContext_OMSetRenderTargets(ctx, 1, &view, NULL);
    ID3D11DeviceContext_RSSetViewports(ctx, 1, &port);
    ID3D11DeviceContext_ClearRenderTargetView(ctx, view, gray);
    rectangle(-1, 1, 1, -1, 1, 1, 1, 1);             // top left: the texture itself
    rectangle(0, 0, 1, -1, 1, 1, 1, 0.5f);           // bottom right: half transparent
}
// The texture has red left and blue right. Pixels are 0xAABBGGRR here.
static void check(const unsigned char *data, unsigned pitch, unsigned w, unsigned h, int bgra, unsigned code) {
    const struct { unsigned x, y, color; } points[] = {
        {w / 8, h / 8, 0xff0000ff}, {w * 3 / 8, h / 8, 0xffff0000},
        {w * 3 / 4, h / 8, 0xff333333}, {w / 8, h * 3 / 4, 0xff333333},
        {w * 5 / 8, h * 3 / 4, 0xff1a1a99}, {w * 7 / 8, h * 3 / 4, 0xff991a1a},
    };
    for (unsigned i = 0; i < 6; i++) {
        unsigned p = *(const unsigned *)(data + points[i].y * pitch + points[i].x * 4);
        if (bgra) p = (p & 0xff00ff00) | (p >> 16 & 255) | (p & 255) << 16;
        p |= 0xff000000;
        if (!near_to(p, points[i].color)) {
            put("D3D11DRAW pixel ", p & 0xffffff);
            need(0, code + i);
        }
    }
}

void mainCRTStartup(void) {
    int own = 0;
    for (const WCHAR *c = GetCommandLineW(); *c; c++)
        if (c[0] == ' ' && c[1] == 'g' && c[2] == 'a' && c[3] == 'm' && c[4] == 'e') own = 1;
    if (own) {
        SetEnvironmentVariableW(L"VK_DRIVER_FILES", L"C:\\game\\vulkan.json");
        need(LoadLibraryW(L"C:\\game\\dxgi.dll") != NULL, 10);
    }
    LONGLONG start = ticks();
    HMODULE library = LoadLibraryW(own ? L"C:\\game\\d3d11.dll" : L"d3d11.dll");
    need(library != NULL, 11);
    __typeof__(D3D11CreateDevice) *create = (void *)GetProcAddress(library, "D3D11CreateDevice");
    need(create != NULL, 12);
    const D3D_FEATURE_LEVEL wanted[] = {D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0,
                                        D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0};
    D3D_FEATURE_LEVEL level = 0;
    HRESULT hr = create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, wanted, 4,
                        D3D11_SDK_VERSION, &dev, &level, &ctx);
    if (hr) put("D3D11DRAW hardware ", hr);
    if (hr) hr = create(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, wanted, 4,
                        D3D11_SDK_VERSION, &dev, &level, &ctx);
    if (hr) put("D3D11DRAW warp ", hr);
    need(!hr && dev && ctx, 13);
    put("D3D11DRAW level ", level >> 8);
    put("D3D11DRAW device us ", micros(start));

    ID3D11VertexShader *vs = NULL;
    ID3D11PixelShader *ps = NULL;
    ID3D11InputLayout *layout = NULL;
    const D3D11_INPUT_ELEMENT_DESC element = {"POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0,
                                              D3D11_INPUT_PER_VERTEX_DATA, 0};
    need(!ID3D11Device_CreateVertexShader(dev, vertex_code, sizeof(vertex_code), NULL, &vs), 20);
    need(!ID3D11Device_CreatePixelShader(dev, pixel_code, sizeof(pixel_code), NULL, &ps), 21);
    need(!ID3D11Device_CreateInputLayout(dev, &element, 1, vertex_code, sizeof(vertex_code), &layout), 22);
    const float corners[12] = {0, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1};
    D3D11_BUFFER_DESC bd = {sizeof(corners), D3D11_USAGE_IMMUTABLE, D3D11_BIND_VERTEX_BUFFER, 0, 0, 0};
    const D3D11_SUBRESOURCE_DATA bytes = {corners, 0, 0};
    ID3D11Buffer *vertices = NULL;
    need(!ID3D11Device_CreateBuffer(dev, &bd, &bytes, &vertices), 23);
    bd = (D3D11_BUFFER_DESC){32, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER, 0, 0, 0};
    need(!ID3D11Device_CreateBuffer(dev, &bd, NULL, &place), 24);

    const unsigned texels[2] = {0xff0000ff, 0xffff0000};
    D3D11_TEXTURE2D_DESC td = {2, 1, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_IMMUTABLE,
                               D3D11_BIND_SHADER_RESOURCE, 0, 0};
    const D3D11_SUBRESOURCE_DATA image = {texels, 8, 0};
    ID3D11Texture2D *texture = NULL, *target = NULL, *copy = NULL, *back = NULL;
    ID3D11ShaderResourceView *source = NULL;
    ID3D11RenderTargetView *view = NULL, *screen = NULL;
    need(!ID3D11Device_CreateTexture2D(dev, &td, &image, &texture), 25);
    need(!ID3D11Device_CreateShaderResourceView(dev, (ID3D11Resource *)texture, NULL, &source), 26);
    D3D11_SAMPLER_DESC sd = {.Filter = D3D11_FILTER_MIN_MAG_MIP_POINT, .AddressU = D3D11_TEXTURE_ADDRESS_CLAMP,
                             .AddressV = D3D11_TEXTURE_ADDRESS_CLAMP, .AddressW = D3D11_TEXTURE_ADDRESS_CLAMP,
                             .ComparisonFunc = D3D11_COMPARISON_NEVER, .MaxLOD = D3D11_FLOAT32_MAX};
    ID3D11SamplerState *sampler = NULL;
    need(!ID3D11Device_CreateSamplerState(dev, &sd, &sampler), 27);
    D3D11_BLEND_DESC blend = {.RenderTarget[0] = {TRUE, D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_INV_SRC_ALPHA,
        D3D11_BLEND_OP_ADD, D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_OP_ADD, 15}};
    ID3D11BlendState *mix = NULL;
    need(!ID3D11Device_CreateBlendState(dev, &blend, &mix), 28);
    D3D11_RASTERIZER_DESC rd = {.FillMode = D3D11_FILL_SOLID, .CullMode = D3D11_CULL_NONE, .DepthClipEnable = TRUE};
    ID3D11RasterizerState *raster = NULL;
    need(!ID3D11Device_CreateRasterizerState(dev, &rd, &raster), 29);

    const UINT stride = 8, offset = 0;
    ID3D11DeviceContext_IASetInputLayout(ctx, layout);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &vertices, &stride, &offset);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D11DeviceContext_VSSetShader(ctx, vs, NULL, 0);
    ID3D11DeviceContext_VSSetConstantBuffers(ctx, 0, 1, &place);
    ID3D11DeviceContext_PSSetShader(ctx, ps, NULL, 0);
    ID3D11DeviceContext_PSSetConstantBuffers(ctx, 0, 1, &place);
    ID3D11DeviceContext_PSSetShaderResources(ctx, 0, 1, &source);
    ID3D11DeviceContext_PSSetSamplers(ctx, 0, 1, &sampler);
    ID3D11DeviceContext_OMSetBlendState(ctx, mix, NULL, ~0u);
    ID3D11DeviceContext_RSSetState(ctx, raster);

    td = (D3D11_TEXTURE2D_DESC){SIDE, SIDE, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                                D3D11_BIND_RENDER_TARGET, 0, 0};
    need(!ID3D11Device_CreateTexture2D(dev, &td, NULL, &target), 30);
    need(!ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)target, NULL, &view), 31);
    td.BindFlags = 0;
    td.Usage = D3D11_USAGE_STAGING;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    need(!ID3D11Device_CreateTexture2D(dev, &td, NULL, &copy), 32);
    start = ticks();
    scene(view, SIDE, SIDE);
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)copy, (ID3D11Resource *)target);
    D3D11_MAPPED_SUBRESOURCE map;
    need(!ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)copy, 0, D3D11_MAP_READ, 0, &map), 33);
    put("D3D11DRAW first image us ", micros(start));
    check(map.pData, map.RowPitch, SIDE, SIDE, 0, 40);
    ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)copy, 0);
    put("D3D11DRAW texture ok ", 1);

    // The same picture through a swap chain, read back from the window.
    WNDCLASSW wc = {.lpfnWndProc = procedure, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"D3D11Draw"};
    RegisterClassW(&wc);
    HWND window = CreateWindowExW(0, wc.lpszClassName, L"D3D11", WS_POPUP | WS_VISIBLE, 100, 100, 800, 600, NULL, NULL,
                                  wc.hInstance, NULL);
    need(window != NULL, 50);
    IDXGIDevice *dxgi = NULL;
    IDXGIAdapter *adapter = NULL;
    IDXGIFactory2 *factory = NULL;
    IDXGISwapChain1 *chain = NULL;
    need(!ID3D11Device_QueryInterface(dev, &IID_IDXGIDevice, (void **)&dxgi), 51);
    need(!IDXGIDevice_GetAdapter(dxgi, &adapter), 52);
    need(!IDXGIAdapter_GetParent(adapter, &IID_IDXGIFactory2, (void **)&factory), 53);
    DXGI_SWAP_CHAIN_DESC1 cd = {.Width = 800, .Height = 600, .Format = DXGI_FORMAT_B8G8R8A8_UNORM, .SampleDesc = {1, 0},
                                .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 2,
                                .SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL};
    hr = IDXGIFactory2_CreateSwapChainForHwnd(factory, (IUnknown *)dev, window, &cd, NULL, NULL, &chain);
    if (hr) put("D3D11DRAW chain ", hr);
    need(!hr, 54);
    enum { FRAMES = 60 };
    start = ticks();
    for (unsigned i = 0; i < FRAMES; i++) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        need(!IDXGISwapChain1_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back), 55);
        need(!ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)back, NULL, &screen), 56);
        scene(screen, 800, 600);
        hr = IDXGISwapChain1_Present(chain, 0, 0);
        if (hr) put("D3D11DRAW present ", hr);
        need(!hr, 57);
        ID3D11RenderTargetView_Release(screen);
        ID3D11Texture2D_Release(back);
    }
    put("D3D11DRAW frame us ", micros(start) / FRAMES);
    Sleep(300);
    static unsigned shot[800 * 600];
    BITMAPINFO info = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 800, -600, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    void *bits = NULL;
    HDC dc = GetDC(window), memory = CreateCompatibleDC(dc);
    HBITMAP bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    need(bitmap && bits, 58);
    SelectObject(memory, bitmap);
    need(BitBlt(memory, 0, 0, 800, 600, dc, 0, 0, SRCCOPY), 59);
    GdiFlush();
    for (unsigned i = 0; i < 800 * 600; i++) shot[i] = ((unsigned *)bits)[i];
    check((unsigned char *)shot, 3200, 800, 600, 1, 60);
    put("D3D11DRAW window ok ", 1);
    need(!IDXGISwapChain2_GetFrameLatencyWaitableObject((IDXGISwapChain2 *)chain), 70);
    IDXGISwapChain1_Release(chain);
    ID3D11DeviceContext_ClearState(ctx);
    ID3D11DeviceContext_Flush(ctx);

    // A chain the program waits for, made by the older entry point.
    DXGI_SWAP_CHAIN_DESC od = {.BufferDesc = {800, 600, {0, 0}, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0}, .SampleDesc = {1, 0},
                               .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 3, .OutputWindow = window,
                               .Windowed = TRUE, .SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD,
                               .Flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT};
    IDXGISwapChain *old = NULL;
    IDXGISwapChain2 *second = NULL;
    need(!IDXGIFactory2_CreateSwapChain(factory, (IUnknown *)dev, &od, &old), 71);
    need(!IDXGISwapChain_QueryInterface(old, &IID_IDXGISwapChain2, (void **)&second), 72);
    HANDLE ready = IDXGISwapChain2_GetFrameLatencyWaitableObject(second);
    need(ready != NULL, 73);
    UINT latency = 0;
    need(!IDXGISwapChain2_GetMaximumFrameLatency(second, &latency) && latency == 1, 74);
    need(!WaitForSingleObject(ready, 0) && WaitForSingleObject(ready, 0) == WAIT_TIMEOUT, 75);
    need(!IDXGISwapChain2_Present(second, 0, 0) && !WaitForSingleObject(ready, 1000), 76);
    need(!IDXGISwapChain2_SetMaximumFrameLatency(second, 2) && !WaitForSingleObject(ready, 0), 77);
    need(IDXGISwapChain2_SetMaximumFrameLatency(second, 0) != 0, 78);
    need(IDXGISwapChain2_ResizeBuffers(second, 0, 400, 300, DXGI_FORMAT_UNKNOWN, 0) != 0, 79);
    need(!IDXGISwapChain2_ResizeBuffers(second, 0, 400, 300, DXGI_FORMAT_UNKNOWN, od.Flags), 80);
    CloseHandle(ready);
    IDXGISwapChain2_Release(second);
    IDXGISwapChain_Release(old);
    put("D3D11DRAW waitable ok ", 1);
    ExitProcess(0);
}
