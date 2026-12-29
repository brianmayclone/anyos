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
#include <string.h>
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
    "V flat(uint i : SV_VertexID) { V o; o.at = float4(i == 1 ? 3 : turn.x - 1, i == 2 ? -3 : 1, turn.y, 1); o.uv = 0; o.light = turn.z; return o; }\n"
    // Eight horizontal bands with a moving left edge above eight vertical
    // bands with a moving top edge. Keep the scissor fixed at the full target.
    "V grid(uint i : SV_VertexID) { uint b = i / 6, j = b % 8; float f = (2*j+1)/16.0;\n"
    "  float4 r = b < 8 ? float4(32+f,4*j,64,4*j+4) : float4(8*j,48+f,8*j+8,64);\n"
    "  uint k = i % 6; float2 p = float2(k==1||k==2||k==4 ? r.z:r.x, k==2||k>=4 ? r.w:r.y);\n"
    "  V o; o.at = float4(p.x/32-1,1-p.y/32,0.5,1); o.uv=0; o.light=0; return o; }\n"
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

// Standard 4x positions in sixteenths. The grid edges use odd sixteenths
// so neither these positions nor the center can lie directly on an edge.
static int check_grid(const D3D11_MAPPED_SUBRESOURCE *seen, UINT quality) {
    static const UINT positions[2][4] = {{6, 14, 2, 10}, {2, 6, 10, 14}};
    UINT wrong[4] = {0}, masks[2][4] = {{0}}, other = 0, standard_wrong = 0;
    for (UINT y = 0; y < 64; ++y) {
        const UINT *row = (const UINT *)((const BYTE *)seen->pData + y * seen->RowPitch);
        for (UINT x = 0; x < 64; ++x) {
            UINT axis = y >= 32, band = axis ? x / 8 : y / 4;
            UINT coord = axis ? y : x, edge = axis ? 48 : 32;
            for (UINT k = 0; k < 4; ++k) {
                UINT threshold = 16 * edge + 2 * band + 1;
                UINT standard = 16 * coord + positions[axis][k] > threshold ? 255 : 0;
                UINT center = 16 * coord + 8 > threshold ? 255 : 0;
                UINT expected = quality == D3D11_CENTER_MULTISAMPLE_PATTERN ? center : standard;
                UINT value = (row[x] >> (8 * k)) & 255;
                if (coord == edge && value == 255) masks[axis][k] |= 1u << band;
                standard_wrong += value != standard;
                wrong[k] += value != expected;
                other += coord != edge && value != expected;
            }
        }
    }
    char line[192];
    DWORD written;
    int n = snprintf(line, sizeof line, "D3D11GRID q=%08x x=%02x/%02x/%02x/%02x y=%02x/%02x/%02x/%02x wrong=%u/%u/%u/%u other=%u vs_standard=%u\n",
                     quality, masks[0][0], masks[0][1], masks[0][2], masks[0][3],
                     masks[1][0], masks[1][1], masks[1][2], masks[1][3],
                     wrong[0], wrong[1], wrong[2], wrong[3], other, standard_wrong);
    CHECK(n > 0 && (size_t)n < sizeof line);
    CHECK(WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &written, NULL) && written == (DWORD)n);
    return (wrong[0] | wrong[1] | wrong[2] | wrong[3]) != 0;
}

// Read the green channel of each sample into its own RGBA8 channel.
// Use a fresh full-screen triangle and a single-sample target, without resolve.
static int raw_edge(ID3D11Device *device, ID3D11DeviceContext *c, UINT quality,
                    ID3D11Texture2D *multi, ID3D11RenderTargetView *one,
                    ID3D11Texture2D *single, ID3D11Texture2D *read, UINT side, int grid) {
    static const char code[] =
        "Texture2DMS<float4,4> src : register(t0);"
        "float4 fetch(float4 pos : SV_Position) : SV_Target { int2 p = int2(pos.xy);"
        "return float4(src.Load(p,0).g,src.Load(p,1).g,src.Load(p,2).g,src.Load(p,3).g); }";
    ID3DBlob *blob;
    NEED(D3DCompile(code, sizeof code - 1, NULL, NULL, NULL, "fetch", "ps_5_0", 0, 0, &blob, NULL));
    ID3D11PixelShader *fetch;
    NEED(device->lpVtbl->CreatePixelShader(device, CODE(blob), &fetch));
    ID3D11ShaderResourceView *view;
    NEED(ID3D11Device_CreateShaderResourceView(device, (void *)multi, NULL, &view));
    const float zero[4] = {0};
    D3D11_BUFFER_DESC cb = {16, D3D11_USAGE_IMMUTABLE, D3D11_BIND_CONSTANT_BUFFER, 0, 0, 0};
    D3D11_SUBRESOURCE_DATA data = {zero, 0, 0};
    ID3D11Buffer *constants;
    NEED(ID3D11Device_CreateBuffer(device, &cb, &data, &constants));
    ID3D11DeviceContext_VSSetConstantBuffers(c, 0, 1, &constants);
    ID3D11DeviceContext_PSSetShader(c, fetch, NULL, 0);
    ID3D11DeviceContext_PSSetShaderResources(c, 0, 1, &view);
    // Valid fetch channels are 0 or 255. Mark any skipped writes on reuse.
    const float sentinel[4] = {0.5f, 0.5f, 0.5f, 0.5f};
    ID3D11DeviceContext_ClearRenderTargetView(c, one, sentinel);
    ID3D11DeviceContext_OMSetRenderTargets(c, 1, &one, NULL);
    ID3D11DeviceContext_Draw(c, 3, 0);
    ID3D11DeviceContext_OMSetRenderTargets(c, 0, NULL, NULL);
    ID3D11ShaderResourceView *empty = NULL;
    ID3D11DeviceContext_PSSetShaderResources(c, 0, 1, &empty);
    ID3D11ShaderResourceView_Release(view);
    ID3D11Buffer_Release(constants);
    ID3D11PixelShader_Release(fetch);
    ID3D10Blob_Release(blob);
    ID3D11DeviceContext_CopyResource(c, (void *)read, (void *)single);
    D3D11_MAPPED_SUBRESOURCE seen;
    NEED(ID3D11DeviceContext_Map(c, (void *)read, 0, D3D11_MAP_READ, 0, &seen));
    CHECK(seen.RowPitch >= side * 4);
    if (grid) {
        CHECK(side == 64);
        int result = check_grid(&seen, quality);
        ID3D11DeviceContext_Unmap(c, (void *)read, 0);
        return result;
    }
    UINT wrong[4] = {0}, edge = 0, same = 0;
    for (UINT y = 0; y < side; ++y) {
        const UINT *row = (const UINT *)((const BYTE *)seen.pData + y * seen.RowPitch);
        if (!y) edge = row[side / 2];
        same += edge == row[side / 2];
        for (UINT x = 0; x < side; ++x) {
            // The standard 4x sample at index 2 has x=1/8.
            UINT expected = x < side / 2 ? 0 : 0xffffffffu;
            if (x == side / 2 && quality != D3D11_CENTER_MULTISAMPLE_PATTERN) expected = 0xff00ffffu;
            for (UINT k = 0; k < 4; ++k)
                wrong[k] += ((row[x] ^ expected) >> (8 * k) & 255) != 0;
        }
    }
    ID3D11DeviceContext_Unmap(c, (void *)read, 0);
    char line[160];
    DWORD written;
    int n = snprintf(line, sizeof line, "D3D11RAW q=%08x green=%08x same=%u wrong=%u/%u/%u/%u of %u\n",
                     quality, edge, same, wrong[0], wrong[1], wrong[2], wrong[3], side * side);
    CHECK(n > 0 && (size_t)n < sizeof line);
    CHECK(WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &written, NULL) && written == (DWORD)n);
    return (wrong[0] | wrong[1] | wrong[2] | wrong[3]) != 0;
}

enum edge_mode { CLIP, RESOLVED, RAW, GRID, GRID_SWITCH };

// The pattern probe moves the left triangle edge to x=32.25 with a full
// scissor. The clip probe keeps the triangle fixed and moves the scissor.
static int edge_test(UINT quality, enum edge_mode pattern, ID3D11Device *device, ID3D11DeviceContext *c,
                        ID3D11VertexShader *whole, ID3D11PixelShader *solid) {
    enum { SIDE = 64 };
    const float green[] = {pattern ? 1.0f + 0.5f / SIDE : 0, 0.5f, 0, 1}, red[] = {1, 0, 0, 1};
    const D3D11_BUFFER_DESC cb = {16, D3D11_USAGE_IMMUTABLE, D3D11_BIND_CONSTANT_BUFFER, 0, 0, 0};
    const D3D11_SUBRESOURCE_DATA data = {green, 0, 0};
    ID3D11Buffer *constants;
    NEED(ID3D11Device_CreateBuffer(device, &cb, &data, &constants));
    ID3D11DeviceContext_VSSetConstantBuffers(c, 0, 1, &constants);
    ID3D11DeviceContext_PSSetConstantBuffers(c, 0, 1, &constants);
    ID3D11DeviceContext_VSSetShader(c, whole, NULL, 0);
    ID3D11DeviceContext_PSSetShader(c, solid, NULL, 0);
    ID3D11DeviceContext_IASetPrimitiveTopology(c, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    const D3D11_VIEWPORT viewport = {0, 0, SIDE, SIDE, 0, 1};
    ID3D11DeviceContext_RSSetViewports(c, 1, &viewport);
    const D3D11_RASTERIZER_DESC raster = {.FillMode = D3D11_FILL_SOLID, .CullMode = D3D11_CULL_NONE,
        .DepthClipEnable = TRUE, .ScissorEnable = TRUE, .MultisampleEnable = TRUE};
    ID3D11RasterizerState *state;
    NEED(ID3D11Device_CreateRasterizerState(device, &raster, &state));
    ID3D11DeviceContext_RSSetState(c, state);

    const DXGI_FORMAT format = DXGI_FORMAT_R8G8B8A8_UNORM;
    D3D11_TEXTURE2D_DESC desc = {SIDE, SIDE, 1, 1, format, {1, 0}, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0};
    ID3D11Texture2D *read, *single, *multi;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &read));
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.CPUAccessFlags = 0;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &single));
    desc.SampleDesc.Count = 4;
    desc.SampleDesc.Quality = quality;
    int grid_mode = pattern == GRID || pattern == GRID_SWITCH;
    if (pattern == RAW || grid_mode) desc.BindFlags |= D3D11_BIND_SHADER_RESOURCE;
    NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &multi));
    ID3D11RenderTargetView *one, *four;
    NEED(ID3D11Device_CreateRenderTargetView(device, (void *)single, NULL, &one));
    NEED(ID3D11Device_CreateRenderTargetView(device, (void *)multi, NULL, &four));

    if (grid_mode) {
        ID3DBlob *code = shader("grid", "vs_5_0");
        ID3D11VertexShader *grid;
        CHECK(code);
        NEED(device->lpVtbl->CreateVertexShader(device, CODE(code), &grid));
        ID3D10Blob_Release(code);

        // Quality is immutable. Switch between two targets on one context,
        // then draw to the first target again with the original shader objects.
        ID3D11Texture2D *textures[2] = {multi, NULL};
        ID3D11RenderTargetView *targets[2] = {four, NULL};
        UINT qualities[2] = {quality, quality == D3D11_CENTER_MULTISAMPLE_PATTERN
            ? D3D11_STANDARD_MULTISAMPLE_PATTERN : D3D11_CENTER_MULTISAMPLE_PATTERN};
        if (pattern == GRID_SWITCH) {
            desc.SampleDesc.Quality = qualities[1];
            NEED(ID3D11Device_CreateTexture2D(device, &desc, NULL, &textures[1]));
            NEED(ID3D11Device_CreateRenderTargetView(device, (void *)textures[1], NULL, &targets[1]));
        }
        const D3D11_RECT full = {0, 0, SIDE, SIDE};
        ID3D11DeviceContext_RSSetScissorRects(c, 1, &full);
        ID3D11DeviceContext_OMSetBlendState(c, NULL, NULL, 15);
        int result = 0;
        for (int pass = 0; pass < (pattern == GRID_SWITCH ? 3 : 1); ++pass) {
            int index = pass % 2;
            ID3D11DeviceContext_VSSetShader(c, grid, NULL, 0);
            ID3D11DeviceContext_PSSetShader(c, solid, NULL, 0);
            ID3D11DeviceContext_ClearRenderTargetView(c, targets[index], red);
            ID3D11DeviceContext_OMSetRenderTargets(c, 1, &targets[index], NULL);
            ID3D11DeviceContext_Draw(c, 16 * 6, 0);
            ID3D11DeviceContext_OMSetRenderTargets(c, 0, NULL, NULL);
            ID3D11DeviceContext_VSSetShader(c, whole, NULL, 0);
            result |= raw_edge(device, c, qualities[index], textures[index], one, single, read, SIDE, 1);
        }
        return result;
    }
    static const struct { UINT samples, mask, covered; } cases[] = {
        {1, 1, 1}, {4, 1, 1}, {4, 2, 1}, {4, 4, 1}, {4, 8, 1}, {4, 5, 2}, {4, 7, 3}, {4, 15, 4}
    };
    static const int edges[] = {0, 32, 48};
    UINT total = 0;
    for (UINT i = 0; i < (pattern ? 1 : ARRAYSIZE(cases)); ++i) {
        UINT samples = pattern ? 4 : cases[i].samples;
        UINT mask = pattern ? 15 : cases[i].mask;
        ID3D11RenderTargetView *target = samples == 1 ? one : four;
        for (UINT j = 0; j < (pattern ? 1 : ARRAYSIZE(edges)); ++j) {
            int edge = edges[j];
            const D3D11_RECT rect = {edge, 0, SIDE, SIDE};
            ID3D11DeviceContext_ClearRenderTargetView(c, target, red);
            ID3D11DeviceContext_OMSetRenderTargets(c, 1, &target, NULL);
            ID3D11DeviceContext_OMSetBlendState(c, NULL, NULL, mask);
            ID3D11DeviceContext_RSSetScissorRects(c, 1, &rect);
            ID3D11DeviceContext_Draw(c, 3, 0);
            ID3D11DeviceContext_OMSetRenderTargets(c, 0, NULL, NULL);
            if (pattern == RAW) return raw_edge(device, c, quality, multi, one, single, read, SIDE, 0);
            if (samples == 4) ID3D11DeviceContext_ResolveSubresource(c, (void *)single, 0, (void *)multi, 0, format);
            ID3D11DeviceContext_CopyResource(c, (void *)read, (void *)single);
            D3D11_MAPPED_SUBRESOURCE seen;
            NEED(ID3D11DeviceContext_Map(c, (void *)read, 0, D3D11_MAP_READ, 0, &seen));
            CHECK(seen.RowPitch >= SIDE * 4);
            UINT wrong = 0, adjacent = 0, first = 0, edge_pixel = 0;
            for (int y = 0; y < SIDE; ++y) {
                const UINT *row = (const UINT *)((const BYTE *)seen.pData + y * seen.RowPitch);
                for (int x = 0; x < SIDE; ++x) {
                    UINT p = row[x];
                    int r = p & 255, g = (p >> 8) & 255;
                    int expected = x < edge ? 0 : 255 * cases[i].covered * 4 / samples;
                    if (pattern) {
                        // Three standard positions are right of .25, as is the center.
                        int covered = quality == D3D11_CENTER_MULTISAMPLE_PATTERN ? 4 : 3;
                        expected = x < SIDE / 2 ? 0 : x == SIDE / 2 ? 255 * covered : 1020;
                        if (x == SIDE / 2 && !y) edge_pixel = p;
                    }
                    if ((p >> 16) == 0xff00 && abs(4 * g - expected) < 4 &&
                        abs(4 * r - (1020 - expected)) < 4) continue;
                    if (!wrong) first = p;
                    ++wrong;
                    adjacent += x == (pattern ? SIDE / 2 : edge - 1);
                }
            }
            ID3D11DeviceContext_Unmap(c, (void *)read, 0);
            if (pattern) {
                char line[128];
                DWORD written;
                int n = snprintf(line, sizeof line, "D3D11EDGE q=%08x pixel=%08x wrong=%u column=%u of %u\n",
                                 quality, edge_pixel, wrong, adjacent, SIDE * SIDE);
                CHECK(n > 0 && (size_t)n < sizeof line);
                CHECK(WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &written, NULL) && written == (DWORD)n);
                return wrong ? 1 : 0;
            }
            printf("D3D11CLIP samples=%u mask=%u edge=%d wrong=%u left=%u first=%08x\n",
                   samples, mask, edge, wrong, adjacent, first);
            total += wrong;
        }
    }
    printf("D3D11CLIP wrong=%u of %u\n", total, (UINT)ARRAYSIZE(cases) * (UINT)ARRAYSIZE(edges) * SIDE * SIDE);
    return total ? 1 : 0;
}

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

    if (count == 2 && !strcmp(words[1], "clip")) return edge_test(0, CLIP, device, c, whole, solid);
    if (count >= 2 && (!strcmp(words[1], "edge") || !strcmp(words[1], "raw") ||
                       !strcmp(words[1], "grid") || !strcmp(words[1], "switch"))) {
        if (count != 3) return 22;
        UINT quality;
        if (!strcmp(words[2], "standard")) quality = D3D11_STANDARD_MULTISAMPLE_PATTERN;
        else if (!strcmp(words[2], "center")) quality = D3D11_CENTER_MULTISAMPLE_PATTERN;
        else if (!strcmp(words[2], "zero")) quality = 0;
        else return 22;
        enum edge_mode mode = !strcmp(words[1], "grid") ? GRID : !strcmp(words[1], "raw") ? RAW : RESOLVED;
        if (!strcmp(words[1], "switch")) {
            if (!quality) return 22;
            mode = GRID_SWITCH;
        }
        return edge_test(quality, mode, device, c, whole, solid);
    }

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
    // With "samples" after the duration and texture count, test per-sample
    // depth and resolve before the ordinary all-green and cube controls.
    static const UINT masks[] = {1, 5, 7};
    UINT probes = count > 3 && !strcmp(words[3], "samples") ? 3 : 0;
    DWORD began = GetTickCount(), frames = 0;
    for (; frames < probes + 2 || GetTickCount() - began < seconds * 1000u; frames++) {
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
        if (frames <= probes) { // Near green wins on its samples. Far red fills the rest.
            ID3D11DeviceContext_VSSetShader(c, whole, NULL, 0);
            ID3D11DeviceContext_PSSetShader(c, solid, NULL, 0);
            if (frames < probes) ID3D11DeviceContext_OMSetBlendState(c, NULL, NULL, masks[frames]);
            SET(0, 0.2f, 0, 1);
            ID3D11DeviceContext_Draw(c, 3, 0);
            if (frames < probes) ID3D11DeviceContext_OMSetBlendState(c, NULL, NULL, ~0u);
            SET(0, 0.8f, 1, 0);
            ID3D11DeviceContext_Draw(c, 3, 0);
        } else {
            ID3D11DeviceContext_VSSetShader(c, cube, NULL, 0);
            ID3D11DeviceContext_PSSetShader(c, image, NULL, 0);
            SET((GetTickCount() - began) / 1000.0f, 0, 0, 0);
            ID3D11DeviceContext_DrawInstanced(c, 36, 64, 0, 0);
        }
        ID3D11DeviceContext_ResolveSubresource(c, (void *)back, 0, (void *)color, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
        if (frames < probes + 2) {
            ID3D11DeviceContext_CopyResource(c, (void *)copy, (void *)back);
            NEED(ID3D11DeviceContext_Map(c, (void *)copy, 0, D3D11_MAP_READ, 0, &seen));
            UINT green = 0, other = 0, mixed = 0, wrong = 0;
            CHECK(w && h && seen.RowPitch >= 4 * w);
            for (UINT y = 0; y < h; y++)
                for (UINT x = 0; x < w; x++) {
                    UINT p = ((UINT *)((char *)seen.pData + y * seen.RowPitch))[x];
                    green += p == 0xff00ff00, other += (p & 255) > 60;
                    mixed += p != 0xff331a1a;
                    if (frames < probes) {
                        // Allow either adjacent UNORM value at a fractional average.
                        int g = (p >> 8) & 255, r = p & 255;
                        int expected = 255 * ((int)frames + 1);
                        wrong += (p >> 16) != 0xff00 || abs(4 * g - expected) >= 4 ||
                                 abs(4 * r - (1020 - expected)) >= 4;
                    }
                }
            ID3D11DeviceContext_Unmap(c, (void *)copy, 0);
            printf("D3D11SHADE frame %lu: %u green, %u bright, %u drawn of %u\n", frames, green, other, mixed, w * h);
            if (frames < probes) {
                printf("D3D11SHADE mask %u wrong %u of %u\n", masks[frames], wrong, w * h);
                CHECK(!wrong);
            } else if (frames == probes) CHECK(green == w * h);
            else CHECK(other > w * h / 20 && mixed < w * h);
        }
        NEED(IDXGISwapChain_Present(chain, 0, 0));
        MSG message;
        while (PeekMessageA(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&message);
    }
    printf("D3D11SHADE %lu frames %ux%u in %lu ms\nD3D11SHADE PASS\n", frames, w, h, GetTickCount() - began);
    return 0;
}
