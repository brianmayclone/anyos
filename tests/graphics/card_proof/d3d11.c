// SPDX-License-Identifier: MIT
#define COBJMACROS
#define INITGUID
#include "proof.h"
#include <d3d11.h>
#include <d3dcompiler.h>
#include "scene.hlsl.h"

const char API[] = "Direct3D-11";
static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGISwapChain *chain;
static ID3D11Texture2D *back, *depth, *scene_copy, *work, *work_copy;
static ID3D11RenderTargetView *back_view, *work_view;
static ID3D11DepthStencilView *depth_view;
static ID3D11VertexShader *corner, *whole;
static ID3D11PixelShader *cube, *chained;
static ID3D11RasterizerState *both_sides;
static ID3D11DepthStencilState *nearest, *no_depth;
static ID3D11Buffer *numbers;
static ID3D11Query *finished;

static ID3DBlob *shader(const char *entry, const char *target) {
    ID3DBlob *code = NULL, *errors = NULL;
    HRESULT r = D3DCompile(HLSL, sizeof HLSL - 1, "scene", NULL, NULL, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &errors);
    if (FAILED(r)) say("shader %s %08lx %s", entry, r, errors ? (char *)ID3D10Blob_GetBufferPointer(errors) : "");
    return code;
}
static int texture(UINT w, UINT h, DXGI_FORMAT format, UINT bind, int read, ID3D11Texture2D **out) {
    D3D11_TEXTURE2D_DESC t = {w, h, 1, 1, format, {1, 0}, read ? D3D11_USAGE_STAGING : D3D11_USAGE_DEFAULT, bind,
                              read ? D3D11_CPU_ACCESS_READ : 0, 0};
    TRY(ID3D11Device_CreateTexture2D(device, &t, NULL, out));
    return 1;
}

int api_start(HWND window) {
    DXGI_SWAP_CHAIN_DESC s = {.BufferDesc = {WIDTH, HEIGHT, {0, 1}, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 0}, .SampleDesc = {1, 0},
                              .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 1, .OutputWindow = window,
                              .Windowed = TRUE, .SwapEffect = DXGI_SWAP_EFFECT_DISCARD};
    const D3D_FEATURE_LEVEL wanted = D3D_FEATURE_LEVEL_11_0;
    D3D_FEATURE_LEVEL level;
    TRY(D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &wanted, 1, D3D11_SDK_VERSION, &s, &chain,
                                      &device, &level, &context));
    IDXGIDevice *dxgi;
    IDXGIAdapter *adapter;
    DXGI_ADAPTER_DESC about;
    char name[128], more[64];
    TRY(ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&dxgi));
    TRY(IDXGIDevice_GetAdapter(dxgi, &adapter));
    TRY(IDXGIAdapter_GetDesc(adapter, &about));
    IDXGIAdapter_Release(adapter), IDXGIDevice_Release(dxgi);
    WideCharToMultiByte(CP_UTF8, 0, about.Description, -1, name, sizeof name, NULL, NULL);
    snprintf(more, sizeof more, "level %x, %llu MiB", level, (unsigned long long)about.DedicatedVideoMemory >> 20);
    use_card(name, about.VendorId, about.DeviceId, more);

    TRY(IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back));
    NEED(texture(WIDTH, HEIGHT, DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL, 0, &depth));
    NEED(texture(WIDTH, HEIGHT, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 1, &scene_copy));
    NEED(texture(WORK_SIDE, WORK_SIDE, DXGI_FORMAT_R32_UINT, D3D11_BIND_RENDER_TARGET, 0, &work));
    NEED(texture(WORK_SIDE, WORK_SIDE, DXGI_FORMAT_R32_UINT, 0, 1, &work_copy));
    TRY(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &back_view));
    TRY(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)work, NULL, &work_view));
    TRY(ID3D11Device_CreateDepthStencilView(device, (ID3D11Resource *)depth, NULL, &depth_view));

    ID3DBlob *code[4] = {shader("corner", "vs_5_0"), shader("whole", "vs_5_0"), shader("cube", "ps_5_0"), shader("work", "ps_5_0")};
    for (int i = 0; i < 4; i++) NEED(code[i]);
    const void *bytes[4];
    SIZE_T size[4];
    for (int i = 0; i < 4; i++) bytes[i] = ID3D10Blob_GetBufferPointer(code[i]), size[i] = ID3D10Blob_GetBufferSize(code[i]);
    TRY(ID3D11Device_CreateVertexShader(device, bytes[0], size[0], NULL, &corner));
    TRY(ID3D11Device_CreateVertexShader(device, bytes[1], size[1], NULL, &whole));
    TRY(ID3D11Device_CreatePixelShader(device, bytes[2], size[2], NULL, &cube));
    TRY(ID3D11Device_CreatePixelShader(device, bytes[3], size[3], NULL, &chained));
    for (int i = 0; i < 4; i++) ID3D10Blob_Release(code[i]);

    const D3D11_RASTERIZER_DESC r = {.FillMode = D3D11_FILL_SOLID, .CullMode = D3D11_CULL_NONE, .DepthClipEnable = TRUE};
    const D3D11_DEPTH_STENCIL_DESC on = {.DepthEnable = TRUE, .DepthWriteMask = D3D11_DEPTH_WRITE_MASK_ALL, .DepthFunc = D3D11_COMPARISON_LESS};
    const D3D11_DEPTH_STENCIL_DESC off = {.DepthFunc = D3D11_COMPARISON_ALWAYS};
    const D3D11_BUFFER_DESC b = {.ByteWidth = sizeof(Constants), .Usage = D3D11_USAGE_DEFAULT, .BindFlags = D3D11_BIND_CONSTANT_BUFFER};
    const D3D11_QUERY_DESC q = {D3D11_QUERY_EVENT, 0};
    TRY(ID3D11Device_CreateRasterizerState(device, &r, &both_sides));
    TRY(ID3D11Device_CreateDepthStencilState(device, &on, &nearest));
    TRY(ID3D11Device_CreateDepthStencilState(device, &off, &no_depth));
    TRY(ID3D11Device_CreateBuffer(device, &b, NULL, &numbers));
    TRY(ID3D11Device_CreateQuery(device, &q, &finished));
    return 1;
}

static void prepare(const Constants *k, UINT w, UINT h, ID3D11RenderTargetView *to, int deep, ID3D11VertexShader *v, ID3D11PixelShader *p) {
    const D3D11_VIEWPORT view = {0, 0, w, h, 0, 1};
    ID3D11DeviceContext_UpdateSubresource(context, (ID3D11Resource *)numbers, 0, NULL, k, 0, 0);
    ID3D11DeviceContext_OMSetRenderTargets(context, 1, &to, deep ? depth_view : NULL);
    ID3D11DeviceContext_OMSetDepthStencilState(context, deep ? nearest : no_depth, 0);
    ID3D11DeviceContext_RSSetState(context, both_sides);
    ID3D11DeviceContext_RSSetViewports(context, 1, &view);
    ID3D11DeviceContext_IASetPrimitiveTopology(context, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D11DeviceContext_VSSetShader(context, v, NULL, 0);
    ID3D11DeviceContext_PSSetShader(context, p, NULL, 0);
    ID3D11DeviceContext_VSSetConstantBuffers(context, 0, 1, &numbers);
    ID3D11DeviceContext_PSSetConstantBuffers(context, 0, 1, &numbers);
}
static int fetch(ID3D11Texture2D *from, ID3D11Texture2D *copy, UINT w, UINT h, uint32_t *pixels) {
    D3D11_MAPPED_SUBRESOURCE at;
    ID3D11DeviceContext_CopyResource(context, (ID3D11Resource *)copy, (ID3D11Resource *)from);
    TRY(ID3D11DeviceContext_Map(context, (ID3D11Resource *)copy, 0, D3D11_MAP_READ, 0, &at));
    for (UINT y = 0; y < h; y++) memcpy(pixels + y * w, (char *)at.pData + y * at.RowPitch, w * 4);
    ID3D11DeviceContext_Unmap(context, (ID3D11Resource *)copy, 0);
    return 1;
}

int api_scene(float angle, uint32_t *pixels, int show) {
    const Constants k = constants(angle, 0);
    const float ground[4] = {0.05f, 0.1f, 0.2f, 1};
    prepare(&k, WIDTH, HEIGHT, back_view, 1, corner, cube);
    ID3D11DeviceContext_ClearRenderTargetView(context, back_view, ground);
    ID3D11DeviceContext_ClearDepthStencilView(context, depth_view, D3D11_CLEAR_DEPTH, 1, 0);
    ID3D11DeviceContext_DrawInstanced(context, CORNERS, CUBES, 0, 0);
    if (pixels) NEED(fetch(back, scene_copy, WIDTH, HEIGHT, pixels));
    if (show) TRY(IDXGISwapChain_Present(chain, 0, 0));
    return 1;
}

int api_work(uint32_t rounds, uint32_t seed, uint32_t *pixels) {
    const Constants k = {.rounds = rounds, .seed = seed};
    prepare(&k, WORK_SIDE, WORK_SIDE, work_view, 0, whole, chained);
    ID3D11DeviceContext_Draw(context, 3, 0);
    if (pixels) return fetch(work, work_copy, WORK_SIDE, WORK_SIDE, pixels);
    ID3D11DeviceContext_End(context, (ID3D11Asynchronous *)finished);
    ID3D11DeviceContext_Flush(context);
    HRESULT r;
    for (double until = now() + 20; (r = ID3D11DeviceContext_GetData(context, (ID3D11Asynchronous *)finished, NULL, 0, 0)) == S_FALSE; SwitchToThread())
        NEED(now() < until);
    TRY(r);
    return 1;
}

void api_end(void) {
    if (context) ID3D11DeviceContext_ClearState(context), ID3D11DeviceContext_Release(context);
    if (chain) IDXGISwapChain_Release(chain);
}
