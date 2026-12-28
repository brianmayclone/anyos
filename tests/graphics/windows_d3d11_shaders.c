// SPDX-License-Identifier: MIT
// Direct3D 11 as games use it: shaders compiled at run time, depth, four
// samples per pixel, a texture, a compute shader, and memory that comes and
// goes. Pixels and results are checked. Add seconds to watch the picture.
// i686-w64-mingw32-gcc-posix -Os -msse2 windows_d3d11_shaders.c -ld3d11 -ldxgi -ld3dcompiler_47 -lgdi32 -o OUT.exe
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>
#define NEED(x) do { HRESULT r_ = (x); if (FAILED(r_)) { printf("D3D11SHADE failed line %d %08lx\n", __LINE__, r_); return 1; } } while (0)
#define CHECK(x) do { if (!(x)) { printf("D3D11SHADE wrong line %d\n", __LINE__); return 1; } } while (0)

static const char source[] =
    "cbuffer c : register(b0) { float4 turn; };\n"
    "Texture2D t : register(t0); SamplerState s : register(s0);\n"
    "struct V { float4 at : SV_Position; float2 uv : TEXCOORD; float light : COLOR; };\n"
    "V vs(uint i : SV_VertexID, uint n : SV_InstanceID) {\n"
    "  static const float2 q[6] = { {-1,-1}, {-1,1}, {1,1}, {-1,-1}, {1,1}, {1,-1} };\n"
    "  float2 p = q[i % 6]; float3 v = float3(p, 1);\n"
    "  uint f = i / 6; if (f == 1) v = float3(-p.x, p.y, -1); if (f == 2) v = float3(1, p.y, -p.x);\n"
    "  if (f == 3) v = float3(-1, p.y, p.x); if (f == 4) v = float3(p.x, 1, -p.y); if (f == 5) v = float3(p.x, -1, p.y);\n"
    "  float c, d; sincos(turn.x + n * 0.7, d, c); v = float3(v.x*c + v.z*d, v.y, v.z*c - v.x*d);\n"
    "  sincos(turn.x * 0.6 + n, d, c); v = float3(v.x, v.y*c + v.z*d, v.z*c - v.y*d);\n"
    "  float2 place = float2(n % 8, n / 8) - 3.5; V o; float z = v.z * 0.1 + 2;\n"
    "  o.at = float4((v.xy * 0.08 + place * 0.23) * z, z * 0.25, z); o.uv = p * 0.5 + 0.5; o.light = 0.4 + f * 0.1; return o; }\n"
    "float4 ps(V i) : SV_Target { return float4(t.Sample(s, i.uv).rgb * i.light, 1); }\n"
    "V flat(uint i : SV_VertexID) { V o; o.at = float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, turn.y, 1); o.uv = 0; o.light = turn.z; return o; }\n"
    "float4 solid(V i) : SV_Target { return float4(i.light, turn.w, 0, 1); }\n"
    "RWStructuredBuffer<uint> u : register(u0);\n"
    "[numthreads(64,1,1)] void cs(uint3 id : SV_DispatchThreadID) { u[id.x] = id.x * id.x + 7; }\n";

static ID3DBlob *shader(const char *entry, const char *target) {
    ID3DBlob *code = NULL, *errors = NULL;
    HRESULT r = D3DCompile(source, sizeof source - 1, NULL, NULL, NULL, entry, target, 0, 0, &code, &errors);
    if (FAILED(r)) printf("D3D11SHADE compiler %s %08lx %s\n", entry, r, errors ? (char *)ID3D10Blob_GetBufferPointer(errors) : "");
    return SUCCEEDED(r) ? code : NULL;
}
#define CODE(b) ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b), NULL

int main(int count, char **words) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int seconds = count > 1 ? atoi(words[1]) : 3;
    HWND window = CreateWindowExA(0, "STATIC", "Direct3D 11 shaders", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 816, 639, NULL, NULL, NULL, NULL);
    RECT area;
    GetClientRect(window, &area);
    UINT w = area.right, h = area.bottom;
    DXGI_SWAP_CHAIN_DESC want = {.BufferDesc = {w, h, {0, 1}, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 0}, .SampleDesc = {1, 0},
                                 .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 1, .OutputWindow = window, .Windowed = TRUE};
    ID3D11Device *device; ID3D11DeviceContext *c; IDXGISwapChain *chain; D3D_FEATURE_LEVEL level;
    const D3D_FEATURE_LEVEL need = D3D_FEATURE_LEVEL_11_0;
    HRESULT made = E_FAIL;
    // Without a card, 64-bit programs find only the software device.
    for (int soft = 0; soft < 2 && FAILED(made); soft++)
        made = D3D11CreateDeviceAndSwapChain(NULL, soft ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &need, 1,
                                             D3D11_SDK_VERSION, &want, &chain, &device, &level, &c);
    NEED(made);
    printf("D3D11SHADE level %x, %d bits\n", level, (int)sizeof(void *) * 8);

    ID3DBlob *vs = shader("vs", "vs_5_0"), *ps = shader("ps", "ps_5_0"), *fl = shader("flat", "vs_5_0"),
             *so = shader("solid", "ps_5_0"), *cs = shader("cs", "cs_5_0");
    CHECK(vs && ps && fl && so && cs);
    ID3D11VertexShader *cube, *whole; ID3D11PixelShader *image, *solid; ID3D11ComputeShader *compute;
    NEED(device->lpVtbl->CreateVertexShader(device, CODE(vs), &cube));
    NEED(device->lpVtbl->CreateVertexShader(device, CODE(fl), &whole));
    NEED(device->lpVtbl->CreatePixelShader(device, CODE(ps), &image));
    NEED(device->lpVtbl->CreatePixelShader(device, CODE(so), &solid));
    NEED(device->lpVtbl->CreateComputeShader(device, CODE(cs), &compute));

    // The compute shader
    D3D11_BUFFER_DESC numbers = {4096, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS, 0, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 4};
    ID3D11Buffer *results, *answer; ID3D11UnorderedAccessView *access; D3D11_MAPPED_SUBRESOURCE seen;
    NEED(ID3D11Device_CreateBuffer(device, &numbers, NULL, &results));
    NEED(ID3D11Device_CreateUnorderedAccessView(device, (void *)results, NULL, &access));
    numbers.Usage = D3D11_USAGE_STAGING, numbers.BindFlags = 0, numbers.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    NEED(ID3D11Device_CreateBuffer(device, &numbers, NULL, &answer));
    ID3D11DeviceContext_CSSetShader(c, compute, NULL, 0);
    ID3D11DeviceContext_CSSetUnorderedAccessViews(c, 0, 1, &access, NULL);
    ID3D11DeviceContext_Dispatch(c, 16, 1, 1);
    ID3D11DeviceContext_CopyResource(c, (void *)answer, (void *)results);
    NEED(ID3D11DeviceContext_Map(c, (void *)answer, 0, D3D11_MAP_READ, 0, &seen));
    for (UINT i = 0; i < 1024; i++) CHECK(((UINT *)seen.pData)[i] == i * i + 7);
    ID3D11DeviceContext_Unmap(c, (void *)answer, 0);
    puts("D3D11SHADE compute good");

    // Textures that come and go, more than 4 GiB in total. Each is released
    // while the commands that read it may still wait.
    D3D11_TEXTURE2D_DESC big = {1024, 1024, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, 0};
    ID3D11Texture2D *last, *check;
    NEED(ID3D11Device_CreateTexture2D(device, &big, NULL, &last));
    big.Usage = D3D11_USAGE_STAGING, big.BindFlags = 0, big.CPUAccessFlags = D3D11_CPU_ACCESS_READ | D3D11_CPU_ACCESS_WRITE;
    NEED(ID3D11Device_CreateTexture2D(device, &big, NULL, &check));
    const UINT turns = count > 2 ? atoi(words[2]) : 1200; // 0 for measuring only the drawing
    for (UINT i = 1; i <= turns; i++) {
        ID3D11Texture2D *texture;
        NEED(ID3D11Device_CreateTexture2D(device, &big, NULL, &texture));
        NEED(ID3D11DeviceContext_Map(c, (void *)texture, 0, D3D11_MAP_WRITE, 0, &seen));
        for (UINT y = 0; y < 1024; y++) ((UINT *)((char *)seen.pData + y * seen.RowPitch))[y] = i * 4099 + y;
        ID3D11DeviceContext_Unmap(c, (void *)texture, 0);
        ID3D11DeviceContext_CopyResource(c, (void *)last, (void *)texture);
        ID3D11Texture2D_Release(texture);
        if (i % 50) continue;
        ID3D11DeviceContext_CopyResource(c, (void *)check, (void *)last);
        NEED(ID3D11DeviceContext_Map(c, (void *)check, 0, D3D11_MAP_READ, 0, &seen));
        for (UINT y = 0; y < 1024; y++) CHECK(((UINT *)((char *)seen.pData + y * seen.RowPitch))[y] == i * 4099 + y);
        ID3D11DeviceContext_Unmap(c, (void *)check, 0);
    }
    puts("D3D11SHADE memory good");

    // Four samples per pixel with depth, resolved into the window
    UINT samples = 0;
    NEED(ID3D11Device_CheckMultisampleQualityLevels(device, DXGI_FORMAT_R8G8B8A8_UNORM, 4, &samples));
    CHECK(samples);
    D3D11_TEXTURE2D_DESC desc = {w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {4, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *color, *depth, *copy, *board, *back; ID3D11RenderTargetView *target; ID3D11DepthStencilView *deep;
    ID3D11ShaderResourceView *look; ID3D11SamplerState *sampler; ID3D11Buffer *constants; ID3D11RasterizerState *sides;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &color));
    NEED(ID3D11Device_CreateRenderTargetView(device, (void *)color, NULL, &target));
    desc.Format = DXGI_FORMAT_D24_UNORM_S8_UINT, desc.BindFlags = D3D11_BIND_DEPTH_STENCIL;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &depth));
    NEED(ID3D11Device_CreateDepthStencilView(device, (void *)depth, NULL, &deep));
    D3D11_TEXTURE2D_DESC read = {w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0};
    NEED(ID3D11Device_CreateTexture2D(device, &read, NULL, &copy));
    static UINT texels[64 * 64];
    for (UINT i = 0; i < 4096; i++) texels[i] = (i / 8 + i / 512) & 1 ? 0xff40a0ff : 0xffff8020;
    D3D11_TEXTURE2D_DESC checked = {64, 64, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_IMMUTABLE, D3D11_BIND_SHADER_RESOURCE, 0, 0};
    D3D11_SUBRESOURCE_DATA start = {texels, 256, 0};
    NEED(ID3D11Device_CreateTexture2D(device, &checked, &start, &board));
    NEED(ID3D11Device_CreateShaderResourceView(device, (void *)board, NULL, &look));
    D3D11_SAMPLER_DESC smooth = {.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR, .AddressU = 1, .AddressV = 1, .AddressW = 1,
                                 .ComparisonFunc = D3D11_COMPARISON_NEVER, .MaxLOD = D3D11_FLOAT32_MAX};
    NEED(ID3D11Device_CreateSamplerState(device, &smooth, &sampler));
    D3D11_RASTERIZER_DESC both = {.FillMode = D3D11_FILL_SOLID, .CullMode = D3D11_CULL_NONE, .DepthClipEnable = TRUE, .MultisampleEnable = TRUE};
    NEED(ID3D11Device_CreateRasterizerState(device, &both, &sides));
    D3D11_BUFFER_DESC small = {16, D3D11_USAGE_DYNAMIC, D3D11_BIND_CONSTANT_BUFFER, D3D11_CPU_ACCESS_WRITE, 0, 0};
    NEED(ID3D11Device_CreateBuffer(device, &small, NULL, &constants));
    NEED(IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back));
    D3D11_VIEWPORT view = {0, 0, w, h, 0, 1};
#define SET(a, b, d, e) do { NEED(ID3D11DeviceContext_Map(c, (void *)constants, 0, D3D11_MAP_WRITE_DISCARD, 0, &seen)); \
    float v_[4] = {a, b, d, e}; memcpy(seen.pData, v_, 16); ID3D11DeviceContext_Unmap(c, (void *)constants, 0); } while (0)
    DWORD began = GetTickCount(), frames = 0;
    for (; !frames || GetTickCount() - began < seconds * 1000u; frames++) {
        const float dark[4] = {0.1f, 0.1f, 0.2f, 1};
        ID3D11DeviceContext_OMSetRenderTargets(c, 1, &target, deep);
        ID3D11DeviceContext_RSSetViewports(c, 1, &view);
        ID3D11DeviceContext_RSSetState(c, sides);
        ID3D11DeviceContext_IASetPrimitiveTopology(c, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ID3D11DeviceContext_VSSetConstantBuffers(c, 0, 1, &constants);
        ID3D11DeviceContext_PSSetConstantBuffers(c, 0, 1, &constants);
        ID3D11DeviceContext_PSSetShaderResources(c, 0, 1, &look);
        ID3D11DeviceContext_PSSetSamplers(c, 0, 1, &sampler);
        ID3D11DeviceContext_ClearRenderTargetView(c, target, dark);
        ID3D11DeviceContext_ClearDepthStencilView(c, deep, D3D11_CLEAR_DEPTH, 1, 0);
        if (!frames) { // Near green first, then far red behind it: green has to stay.
            ID3D11DeviceContext_VSSetShader(c, whole, NULL, 0);
            ID3D11DeviceContext_PSSetShader(c, solid, NULL, 0);
            SET(0, 0.2f, 0, 1);
            ID3D11DeviceContext_Draw(c, 3, 0);
            SET(0, 0.8f, 1, 0);
            ID3D11DeviceContext_Draw(c, 3, 0);
        } else {
            ID3D11DeviceContext_VSSetShader(c, cube, NULL, 0);
            ID3D11DeviceContext_PSSetShader(c, image, NULL, 0);
            SET((GetTickCount() - began) / 1000.0f, 0, 0, 0);
            ID3D11DeviceContext_DrawInstanced(c, 36, 64, 0, 0);
        }
        ID3D11DeviceContext_ResolveSubresource(c, (void *)back, 0, (void *)color, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
        if (frames < 2) {
            ID3D11DeviceContext_CopyResource(c, (void *)copy, (void *)back);
            NEED(ID3D11DeviceContext_Map(c, (void *)copy, 0, D3D11_MAP_READ, 0, &seen));
            UINT green = 0, other = 0, mixed = 0;
            for (UINT y = 0; y < h; y++)
                for (UINT x = 0; x < w; x++) {
                    UINT p = ((UINT *)((char *)seen.pData + y * seen.RowPitch))[x];
                    green += p == 0xff00ff00, other += (p & 255) > 60;
                    mixed += p != 0xff331a1a;
                }
            ID3D11DeviceContext_Unmap(c, (void *)copy, 0);
            printf("D3D11SHADE frame %lu: %u green, %u bright, %u drawn of %u\n", frames, green, other, mixed, w * h);
            if (!frames) CHECK(green == w * h);
            else CHECK(other > w * h / 20 && mixed < w * h);
        }
        NEED(IDXGISwapChain_Present(chain, 0, 0));
        MSG message;
        while (PeekMessageA(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&message);
    }
    printf("D3D11SHADE %lu frames %ux%u in %lu ms\nD3D11SHADE PASS\n", frames, w, h, GetTickCount() - began);
    return 0;
}
