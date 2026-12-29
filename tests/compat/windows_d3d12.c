// SPDX-License-Identifier: MIT
// Direct3D 12 without a window: clears a target on a queue, copies it to a
// buffer behind a fence and checks the pixels.
// Optional argument: 1 (default), 2 or 4 samples per pixel.
// At 4 samples, append 1, 2, 4, 5, 7 or 8 to draw green over red with that sample mask.
// Append less or greater after the mask to test per-sample D32 depth.
// Append hdr after less or greater for RGBA16F with green intensity 4.
// Alternatively clip green alone (clip) or a second red draw (over) to the right strip.
// Exit 20 means no device, 21 unsupported sample count, 22 bad argument.
// Other nonzero codes identify the failed step.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <windows.h>
#include <stdio.h>
#include <d3d12.h>
#include <d3dcompiler.h>
#define TRY(n, x) do { HRESULT hr = (x); if (FAILED(hr)) return report(n, hr); } while (0)

static int report(int step, HRESULT hr) {
    static const char digits[] = "0123456789abcdef";
    char text[] = "d3d12: step 00 failed with 00000000\r\n";
    text[12] = (char)('0' + step / 10), text[13] = (char)('0' + step % 10);
    for (int i = 0; i < 8; ++i) text[27 + i] = digits[(DWORD)hr >> (28 - 4 * i) & 15];
    DWORD n;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), text, sizeof text - 1, &n, NULL);
    return step;
}

static int mismatch(int step, int x, int y, DWORD value) {
    char text[] = "d3d12: pixel (00,00)\r\n";
    text[14] += x / 10;
    text[15] += x % 10;
    text[17] += y / 10;
    text[18] += y % 10;
    DWORD n;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), text, sizeof text - 1, &n, NULL);
    return report(step, value);
}

enum { SIDE = 64, RIGHT_EDGE = 3 * SIDE / 4 };
enum clip_mode { FULL, CLIP_GREEN, CLIP_RED };

struct draw_state {
    ID3D12RootSignature *root;
    ID3D12PipelineState *green, *red;
    ID3D12DescriptorHeap *heap;
    ID3D12Resource *depth;
};

static int prepare_depth(ID3D12Device *device, ID3D12GraphicsCommandList *list,
                         struct draw_state *state, FLOAT initial, D3D12_CPU_DESCRIPTOR_HANDLE *view) {
    D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS levels = {.Format = DXGI_FORMAT_D32_FLOAT, .SampleCount = 4};
    TRY(30, ID3D12Device_CheckFeatureSupport(device, D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS,
                                            &levels, sizeof levels));
    if (!levels.NumQualityLevels) return 31;
    const D3D12_DESCRIPTOR_HEAP_DESC heap = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV, .NumDescriptors = 1};
    TRY(32, ID3D12Device_CreateDescriptorHeap(device, &heap, &IID_ID3D12DescriptorHeap, (void **)&state->heap));
    const D3D12_HEAP_PROPERTIES local = {.Type = D3D12_HEAP_TYPE_DEFAULT};
    const D3D12_RESOURCE_DESC depth = {.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, .Width = SIDE,
        .Height = SIDE, .DepthOrArraySize = 1, .MipLevels = 1, .Format = levels.Format,
        .SampleDesc = {4, 0}, .Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL};
    const D3D12_CLEAR_VALUE clear = {.Format = levels.Format, .DepthStencil = {initial, 0}};
    TRY(33, ID3D12Device_CreateCommittedResource(device, &local, 0, &depth, D3D12_RESOURCE_STATE_DEPTH_WRITE,
                                                 &clear, &IID_ID3D12Resource, (void **)&state->depth));
    *view = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(state->heap);
    ID3D12Device_CreateDepthStencilView(device, state->depth, NULL, *view);
    ID3D12GraphicsCommandList_ClearDepthStencilView(list, *view, D3D12_CLEAR_FLAG_DEPTH, initial, 0, 0, NULL);
    return 0;
}

// The clear-only path stays independent of the shader compiler.
static int draw_samples(HMODULE module, ID3D12Device *device, ID3D12GraphicsCommandList *list,
                      D3D12_CPU_DESCRIPTOR_HANDLE view, DXGI_FORMAT format, UINT mask,
                      D3D12_COMPARISON_FUNC compare, enum clip_mode clip_mode, struct draw_state *state) {
    HMODULE compiler = LoadLibraryA("d3dcompiler_47.dll");
    if (!compiler) return 23;
    __typeof__(&D3DCompile) compile = (void *)GetProcAddress(compiler, "D3DCompile");
    __typeof__(&D3D12SerializeRootSignature) serialize = (void *)GetProcAddress(module, "D3D12SerializeRootSignature");
    if (!compile || !serialize) return 24;
    static const char source[] =
        "float4 vs(uint i : SV_VertexID) : SV_Position {"
        " return float4(4.0*(i & 1)-1.0, 1.0-2.0*(i & 2), 0.5, 1.0); }"
        "float4 ps() : SV_Target { return float4(0,1,0,1); }";
    static const char bright[] = "float4 ps() : SV_Target { return float4(0,4,0,1); }";
    const char *shader = format == DXGI_FORMAT_R16G16B16A16_FLOAT ? bright : source;
    ID3DBlob *vs, *ps, *signature;
    TRY(25, compile(source, sizeof source - 1, NULL, NULL, NULL, "vs", "vs_5_0", 0, 0, &vs, NULL));
    TRY(26, compile(shader, strlen(shader), NULL, NULL, NULL, "ps", "ps_5_0", 0, 0, &ps, NULL));
    const D3D12_ROOT_SIGNATURE_DESC empty = {0};
    TRY(27, serialize(&empty, D3D_ROOT_SIGNATURE_VERSION_1, &signature, NULL));
    TRY(28, ID3D12Device_CreateRootSignature(device, 0, ID3D10Blob_GetBufferPointer(signature),
        ID3D10Blob_GetBufferSize(signature), &IID_ID3D12RootSignature, (void **)&state->root));
    ID3D10Blob_Release(signature);
    D3D12_GRAPHICS_PIPELINE_STATE_DESC desc = {
        .pRootSignature = state->root,
        .VS = {ID3D10Blob_GetBufferPointer(vs), ID3D10Blob_GetBufferSize(vs)},
        .PS = {ID3D10Blob_GetBufferPointer(ps), ID3D10Blob_GetBufferSize(ps)},
        .BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL,
        .SampleMask = mask,
        .RasterizerState = {.FillMode = D3D12_FILL_MODE_SOLID, .CullMode = D3D12_CULL_MODE_NONE,
                            .DepthClipEnable = TRUE, .MultisampleEnable = TRUE},
        .PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        .NumRenderTargets = 1, .RTVFormats = {format}, .SampleDesc = {4, 0}
    };
    D3D12_CPU_DESCRIPTOR_HANDLE dsv;
    if (compare) {
        int error = prepare_depth(device, list, state, compare == D3D12_COMPARISON_FUNC_LESS ? 1 : 0, &dsv);
        if (error) return error;
        desc.DSVFormat = DXGI_FORMAT_D32_FLOAT;
        desc.DepthStencilState.DepthEnable = TRUE;
        desc.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        desc.DepthStencilState.DepthFunc = compare;
    }
    TRY(29, ID3D12Device_CreateGraphicsPipelineState(device, &desc, &IID_ID3D12PipelineState, (void **)&state->green));
    if (compare || clip_mode == CLIP_RED) {
        static const char red[] = "float4 ps() : SV_Target { return float4(1,0,0,1); }";
        ID3DBlob *second;
        TRY(34, compile(red, sizeof red - 1, NULL, NULL, NULL, "ps", "ps_5_0", 0, 0, &second, NULL));
        desc.PS = (D3D12_SHADER_BYTECODE){ID3D10Blob_GetBufferPointer(second), ID3D10Blob_GetBufferSize(second)};
        desc.SampleMask = ~0u;
        TRY(35, ID3D12Device_CreateGraphicsPipelineState(device, &desc, &IID_ID3D12PipelineState, (void **)&state->red));
        ID3D10Blob_Release(second);
    }
    ID3D10Blob_Release(vs);
    ID3D10Blob_Release(ps);
    const D3D12_VIEWPORT viewport = {0, 0, SIDE, SIDE, 0, 1};
    const D3D12_RECT right = {RIGHT_EDGE, 0, SIDE, SIDE};
    const D3D12_RECT rect = {0, 0, SIDE, SIDE};
    ID3D12GraphicsCommandList_SetGraphicsRootSignature(list, state->root);
    ID3D12GraphicsCommandList_SetPipelineState(list, state->green);
    ID3D12GraphicsCommandList_OMSetRenderTargets(list, 1, &view, FALSE, compare ? &dsv : NULL);
    ID3D12GraphicsCommandList_RSSetViewports(list, 1, &viewport);
    ID3D12GraphicsCommandList_RSSetScissorRects(list, 1, clip_mode == CLIP_GREEN ? &right : &rect);
    ID3D12GraphicsCommandList_IASetPrimitiveTopology(list, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D12GraphicsCommandList_DrawInstanced(list, 3, 1, 0, 0);
    if (clip_mode == CLIP_RED) {
        ID3D12GraphicsCommandList_SetPipelineState(list, state->red);
        ID3D12GraphicsCommandList_RSSetScissorRects(list, 1, &right);
        ID3D12GraphicsCommandList_DrawInstanced(list, 3, 1, 0, 0);
    } else if (compare) {
        // Green wrote 0.5. Draw red at 0.25, 0.5 and 0.75 in disjoint strips.
        const LONG edges[] = {0, SIDE / 4, RIGHT_EDGE, SIDE};
        ID3D12GraphicsCommandList_SetPipelineState(list, state->red);
        for (int i = 0; i < 3; ++i) {
            D3D12_VIEWPORT strip = viewport;
            if (i == 0) strip.MaxDepth = 0.5f;
            if (i == 2) strip.MinDepth = 0.5f;
            const D3D12_RECT clip = {edges[i], 0, edges[i + 1], SIDE};
            ID3D12GraphicsCommandList_RSSetViewports(list, 1, &strip);
            ID3D12GraphicsCommandList_RSSetScissorRects(list, 1, &clip);
            ID3D12GraphicsCommandList_DrawInstanced(list, 3, 1, 0, 0);
        }
    }
    return 0;
}

int main(int argc, char **argv) {
    UINT samples = 1;
    if (argc > 1) {
        if (argc > 5 || !argv[1][0] || argv[1][1]) return 22;
        samples = argv[1][0] - '0';
        if (samples != 1 && samples != 2 && samples != 4) return 22;
    }
    UINT mask = 0;
    if (argc >= 3) {
        if (samples != 4 || !argv[2][0] || argv[2][1]) return 22;
        mask = argv[2][0] - '0';
        if (mask != 1 && mask != 2 && mask != 4 && mask != 5 && mask != 7 && mask != 8) return 22;
    }
    D3D12_COMPARISON_FUNC compare = 0;
    enum clip_mode clip_mode = FULL;
    if (argc >= 4) {
        if (!strcmp(argv[3], "less")) compare = D3D12_COMPARISON_FUNC_LESS;
        else if (!strcmp(argv[3], "greater")) compare = D3D12_COMPARISON_FUNC_GREATER;
        else if (!strcmp(argv[3], "clip")) clip_mode = CLIP_GREEN;
        else if (!strcmp(argv[3], "over")) clip_mode = CLIP_RED;
        else return 22;
    }
    BOOL hdr = argc == 5;
    if (hdr && (!compare || strcmp(argv[4], "hdr"))) return 22;
    HMODULE module = LoadLibraryA("d3d12.dll");
    PFN_D3D12_CREATE_DEVICE create = module ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(module, "D3D12CreateDevice") : NULL;
    if (!create) return 20;
    ID3D12Device *device;
    HRESULT made = create(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device);
    if (FAILED(made)) return report(20, made);

    const DXGI_FORMAT format = hdr ? DXGI_FORMAT_R16G16B16A16_FLOAT : DXGI_FORMAT_R8G8B8A8_UNORM;
    const UINT stride = hdr ? 8 : 4;
    const UINT pitch = SIDE * stride;
    if (samples > 1) {
        D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS levels = {.Format = format, .SampleCount = samples};
        TRY(15, ID3D12Device_CheckFeatureSupport(device, D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS,
                                                &levels, sizeof levels));
        if (!levels.NumQualityLevels) {
            ID3D12Device_Release(device);
            return 21;
        }
    }

    ID3D12CommandQueue *queue;
    ID3D12CommandAllocator *allocator;
    ID3D12GraphicsCommandList *list;
    ID3D12DescriptorHeap *heap;
    ID3D12Resource *target, *buffer;
    ID3D12Fence *fence;
    const D3D12_COMMAND_QUEUE_DESC direct = {.Type = D3D12_COMMAND_LIST_TYPE_DIRECT};
    TRY(1, ID3D12Device_CreateCommandQueue(device, &direct, &IID_ID3D12CommandQueue, (void **)&queue));
    TRY(2, ID3D12Device_CreateCommandAllocator(device, direct.Type, &IID_ID3D12CommandAllocator, (void **)&allocator));
    TRY(3, ID3D12Device_CreateCommandList(device, 0, direct.Type, allocator, NULL, &IID_ID3D12GraphicsCommandList, (void **)&list));
    const D3D12_DESCRIPTOR_HEAP_DESC targets = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV, .NumDescriptors = 1};
    TRY(4, ID3D12Device_CreateDescriptorHeap(device, &targets, &IID_ID3D12DescriptorHeap, (void **)&heap));

    D3D12_HEAP_PROPERTIES local = {.Type = D3D12_HEAP_TYPE_DEFAULT}, readback = {.Type = D3D12_HEAP_TYPE_READBACK};
    D3D12_RESOURCE_DESC image = {.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, .Width = SIDE, .Height = SIDE,
        .DepthOrArraySize = 1, .MipLevels = 1, .Format = format, .SampleDesc = {samples, 0},
        .Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET};
    const D3D12_CLEAR_VALUE clear = {.Format = image.Format, .Color = {compare ? 0 : 1, 0, compare ? 1 : (mask ? 0 : 0.2f), 1}};
    TRY(5, ID3D12Device_CreateCommittedResource(device, &local, 0, &image, D3D12_RESOURCE_STATE_RENDER_TARGET, &clear,
                                                &IID_ID3D12Resource, (void **)&target));
    ID3D12Resource *resolved = NULL;
    if (samples > 1) {
        D3D12_RESOURCE_DESC single = image;
        single.SampleDesc.Count = 1;
        TRY(16, ID3D12Device_CreateCommittedResource(device, &local, 0, &single, D3D12_RESOURCE_STATE_RESOLVE_DEST,
                                                     NULL, &IID_ID3D12Resource, (void **)&resolved));
    }
    D3D12_RESOURCE_DESC memory = {.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER, .Width = pitch * SIDE, .Height = 1,
        .DepthOrArraySize = 1, .MipLevels = 1, .SampleDesc = {1, 0}, .Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    TRY(6, ID3D12Device_CreateCommittedResource(device, &readback, 0, &memory, D3D12_RESOURCE_STATE_COPY_DEST, NULL,
                                                &IID_ID3D12Resource, (void **)&buffer));

    D3D12_CPU_DESCRIPTOR_HANDLE view = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
    ID3D12Device_CreateRenderTargetView(device, target, NULL, view);
    ID3D12GraphicsCommandList_ClearRenderTargetView(list, view, clear.Color, 0, NULL);
    struct draw_state state = {0};
    if (mask) {
        int error = draw_samples(module, device, list, view, format, mask, compare, clip_mode, &state);
        if (error) return error;
    }
    D3D12_RESOURCE_BARRIER barrier = {.Transition = {target, 0, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE}};
    if (resolved) {
        barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_RESOLVE_SOURCE;
        ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &barrier);
        ID3D12GraphicsCommandList_ResolveSubresource(list, resolved, 0, target, 0, format);
        barrier.Transition.pResource = resolved;
        barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_RESOLVE_DEST;
        barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
    }
    ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &barrier);
    D3D12_TEXTURE_COPY_LOCATION from = {.pResource = resolved ? resolved : target}, to = {.pResource = buffer, .Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        .PlacedFootprint = {0, {image.Format, SIDE, SIDE, 1, pitch}}};
    ID3D12GraphicsCommandList_CopyTextureRegion(list, &to, 0, 0, 0, &from, NULL);
    TRY(7, ID3D12GraphicsCommandList_Close(list));

    HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
    TRY(8, ID3D12Device_CreateFence(device, 0, 0, &IID_ID3D12Fence, (void **)&fence));
    ID3D12CommandQueue_ExecuteCommandLists(queue, 1, (ID3D12CommandList **)&list);
    TRY(9, ID3D12CommandQueue_Signal(queue, fence, 1));
    TRY(10, ID3D12Fence_SetEventOnCompletion(fence, 1, done));
    if (WaitForSingleObject(done, 20000)) return report(11, 0);
    const BYTE *pixels;
    TRY(12, ID3D12Resource_Map(buffer, 0, NULL, (void **)&pixels));
    int covered = mask == 7 ? 3 : mask == 5 ? 2 : 1;
    int green = 255 * covered;
    int wrong = 0, first = 0;
    int left[SIDE], right[SIDE], count[SIDE] = {0};
    for (int y = 0; y < SIDE; ++y) {
        left[y] = SIDE;
        right[y] = -1;
        for (int x = 0; x < SIDE; ++x) {
            const BYTE *p = pixels + y * pitch + x * stride;
            DWORD value;
            memcpy(&value, p, sizeof value);
            BOOL red = (compare == D3D12_COMPARISON_FUNC_LESS && x < SIDE / 4) ||
                       (compare == D3D12_COMPARISON_FUNC_GREATER && x >= RIGHT_EDGE) ||
                       (clip_mode == CLIP_RED && x >= RIGHT_EDGE) ||
                       (clip_mode == CLIP_GREEN && x < RIGHT_EDGE);
            BOOL bad;
            if (hdr) {
                // Exact binary16 values for (1 - n/4, n, 0, 1) after resolving n green samples.
                static const WORD r[] = {0x3c00, 0x3a00, 0x3800, 0x3400};
                static const WORD g[] = {0, 0x3c00, 0x4000, 0x4200};
                int n = red ? 0 : covered;
                WORD rgba[4];
                memcpy(rgba, p, sizeof rgba);
                bad = rgba[0] != r[n] || rgba[1] != g[n] || rgba[2] || rgba[3] != 0x3c00;
            } else {
                // Permit either adjacent integer for fractional UNORM channels.
                bad = red ? value != 0xff0000ff : !mask ? value != 0xff3300ff :
                    abs(4 * p[1] - green) >= 4 || abs(4 * p[0] - (1020 - green)) >= 4 ||
                    p[2] != 0 || p[3] != 255;
            }
            if (!bad) continue;
            if (!wrong) first = mismatch(red ? 36 : 13, x, y, value);
            ++wrong;
            if (!count[y]) left[y] = x;
            right[y] = x;
            ++count[y];
        }
    }
    // Combine adjacent rows with identical first/last mismatch and count.
    if (wrong) {
        char text[96];
        DWORD written;
        for (int y = 0; y < SIDE; ++y) {
            if (!count[y]) continue;
            int start = y;
            while (y + 1 < SIDE && left[y + 1] == left[start] && right[y + 1] == right[start] &&
                   count[y + 1] == count[start]) ++y;
            int n = snprintf(text, sizeof text, "d3d12: rows %d..%d first=%d last=%d wrong/row=%d\r\n",
                             start, y, left[y], right[y], count[y]);
            WriteFile(GetStdHandle(STD_ERROR_HANDLE), text, n, &written, NULL);
        }
        int n = snprintf(text, sizeof text, "d3d12: wrong %d of %d\r\n", wrong, SIDE * SIDE);
        WriteFile(GetStdHandle(STD_ERROR_HANDLE), text, n, &written, NULL);
    }
    CloseHandle(done);
    if (state.depth) ID3D12Resource_Release(state.depth);
    if (state.heap) ID3D12DescriptorHeap_Release(state.heap);
    if (state.red) ID3D12PipelineState_Release(state.red);
    if (state.green) ID3D12PipelineState_Release(state.green);
    if (state.root) ID3D12RootSignature_Release(state.root);
    ID3D12Resource_Unmap(buffer, 0, NULL);
    if (resolved) ID3D12Resource_Release(resolved);
    ID3D12Fence_Release(fence), ID3D12Resource_Release(buffer), ID3D12Resource_Release(target);
    ID3D12DescriptorHeap_Release(heap), ID3D12GraphicsCommandList_Release(list);
    ID3D12CommandAllocator_Release(allocator), ID3D12CommandQueue_Release(queue);
    return ID3D12Device_Release(device) ? 14 : first;
}
