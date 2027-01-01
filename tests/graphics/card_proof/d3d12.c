// SPDX-License-Identifier: MIT
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include "proof.h"
#include <d3d12.h>
#include <dxgi1_5.h>
#include <d3dcompiler.h>
#include "scene.hlsl.h"

const char API[] = "Direct3D-12";
enum { BUFFERS = 2, ROW = (WIDTH * 4 + 255) & ~255 };
static ID3D12Device *device;
static ID3D12CommandQueue *queue;
static ID3D12CommandAllocator *allocator;
static ID3D12GraphicsCommandList *list;
static ID3D12DescriptorHeap *targets, *depths;
static ID3D12RootSignature *numbers;
static ID3D12PipelineState *cubes, *chained;
static ID3D12Resource *back[BUFFERS], *depth, *work, *scene_copy, *work_copy;
static ID3D12Fence *fence;
static UINT64 value;
static HANDLE done;
static IDXGISwapChain3 *chain;
static UINT step;

static ID3DBlob *shader(const char *entry, const char *target) {
    ID3DBlob *code = NULL, *errors = NULL;
    HRESULT r = D3DCompile(HLSL, sizeof HLSL - 1, "scene", NULL, NULL, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &errors);
    if (FAILED(r)) say("shader %s %08lx %s", entry, r, errors ? (char *)ID3D10Blob_GetBufferPointer(errors) : "");
    return code;
}
static int pipeline(const char *vs, const char *ps, DXGI_FORMAT format, int deep, ID3D12PipelineState **out) {
    ID3DBlob *v = shader(vs, "vs_5_0"), *p = shader(ps, "ps_5_0");
    NEED(v && p);
    D3D12_GRAPHICS_PIPELINE_STATE_DESC d = {
        .pRootSignature = numbers,
        .VS = {ID3D10Blob_GetBufferPointer(v), ID3D10Blob_GetBufferSize(v)},
        .PS = {ID3D10Blob_GetBufferPointer(p), ID3D10Blob_GetBufferSize(p)},
        .BlendState = {.RenderTarget = {{.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL}}},
        .SampleMask = ~0u,
        .RasterizerState = {.FillMode = D3D12_FILL_MODE_SOLID, .CullMode = D3D12_CULL_MODE_NONE, .DepthClipEnable = TRUE},
        .DepthStencilState = {.DepthEnable = deep, .DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL, .DepthFunc = D3D12_COMPARISON_FUNC_LESS},
        .PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        .NumRenderTargets = 1, .RTVFormats = {format}, .DSVFormat = deep ? DXGI_FORMAT_D32_FLOAT : DXGI_FORMAT_UNKNOWN,
        .SampleDesc = {1, 0}};
    TRY(ID3D12Device_CreateGraphicsPipelineState(device, &d, &IID_ID3D12PipelineState, (void **)out));
    ID3D10Blob_Release(v), ID3D10Blob_Release(p);
    return 1;
}
static int resource(int buffer, UINT64 w, UINT h, DXGI_FORMAT format, UINT flags, D3D12_RESOURCE_STATES state, ID3D12Resource **out) {
    const D3D12_HEAP_PROPERTIES heap = {.Type = buffer ? D3D12_HEAP_TYPE_READBACK : D3D12_HEAP_TYPE_DEFAULT};
    const D3D12_RESOURCE_DESC d = {.Dimension = buffer ? D3D12_RESOURCE_DIMENSION_BUFFER : D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        .Width = w, .Height = h, .DepthOrArraySize = 1, .MipLevels = 1, .Format = format, .SampleDesc = {1, 0},
        .Layout = buffer ? D3D12_TEXTURE_LAYOUT_ROW_MAJOR : D3D12_TEXTURE_LAYOUT_UNKNOWN, .Flags = flags};
    D3D12_CLEAR_VALUE clear = {.Format = format};
    clear.DepthStencil.Depth = 1;
    TRY(ID3D12Device_CreateCommittedResource(device, &heap, D3D12_HEAP_FLAG_NONE, &d, state,
        flags & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL ? &clear : NULL, &IID_ID3D12Resource, (void **)out));
    return 1;
}
static D3D12_CPU_DESCRIPTOR_HANDLE target(UINT i) {
    D3D12_CPU_DESCRIPTOR_HANDLE h = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(targets);
    h.ptr += (SIZE_T)i * step;
    return h;
}

// vkd3d looks for the card with the numbers that DXGI names. It writes down if there is none and
// it takes another one, also when the whole driver was exchanged for that of the processor.
static char notes[MAX_PATH];
static void take_notes(void) {
    GetTempPathA(sizeof notes - 24, notes);
    strcat(notes, "proof-d3d12.log");
    DeleteFileA(notes);
    SetEnvironmentVariableA("VKD3D_DEBUG", "info");
    SetEnvironmentVariableA("VKD3D_LOG_FILE", notes);
}
static const char NOT_FOUND[] = "Could not find Vulkan physical device", NO_DEVICE[] = "Failed to create Vulkan device";
// Another version of vkd3d may say it in other words, and then silence would prove nothing.
static int can_say_it(void) {
    char path[MAX_PATH] = "";
    GetModuleFileNameA(GetModuleHandleA("d3d12core.dll"), path, sizeof path);
    FILE *file = fopen(path, "rb");
    if (!file) return 0;
    fseek(file, 0, SEEK_END);
    const long size = ftell(file);
    char *all = size > 0 ? malloc(size) : NULL;
    rewind(file);
    int found = 0;
    if (all && fread(all, 1, size, file) == (size_t)size)
        for (long i = 0; !found && i + (long)sizeof NOT_FOUND <= size; i++) found = !memcmp(all + i, NOT_FOUND, sizeof NOT_FOUND - 1);
    free(all), fclose(file);
    return found;
}
// 1 if the card of DXGI draws, 0 if it is another one, -1 if there are no notes.
static int as_named(void) {
    char line[1024];
    int started = 0, other = 0;
    FILE *file = fopen(notes, "r");
    if (!file) return -1;
    while (fgets(line, sizeof line, file)) {
        started |= strstr(line, "vkd3d_instance_init") != NULL;
        other |= strstr(line, NOT_FOUND) || strstr(line, NO_DEVICE);
    }
    fclose(file);
    return started ? !other : -1;
}

int api_start(HWND window) {
    IDXGIFactory4 *factory;
    IDXGIAdapter *adapter;
    DXGI_ADAPTER_DESC about;
    char name[128];
    take_notes();
    HMODULE module = LoadLibraryA("d3d12.dll");
    PFN_D3D12_CREATE_DEVICE create = module ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(module, "D3D12CreateDevice") : NULL;
    PFN_D3D12_SERIALIZE_ROOT_SIGNATURE serialize =
        module ? (PFN_D3D12_SERIALIZE_ROOT_SIGNATURE)(void *)GetProcAddress(module, "D3D12SerializeRootSignature") : NULL;
    NEED(create && serialize);
    TRY(CreateDXGIFactory1(&IID_IDXGIFactory4, (void **)&factory));
    TRY(IDXGIFactory4_EnumAdapters(factory, 0, &adapter));
    // WXE loads the driver of the processor only after that of the card has failed. The notes
    // may still be in the memory of vkd3d at this time, so they alone prove nothing.
    const HMODULE before = GetModuleHandleA("wxe-vulkan.dll");
    TRY(create((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device));
    TRY(IDXGIAdapter_GetDesc(adapter, &about));
    IDXGIAdapter_Release(adapter);
    WideCharToMultiByte(CP_UTF8, 0, about.Description, -1, name, sizeof name, NULL, NULL);
    D3D12_FEATURE_DATA_ARCHITECTURE kind = {0};
    ID3D12Device_CheckFeatureSupport(device, D3D12_FEATURE_ARCHITECTURE, &kind, sizeof kind);
    const char *memory = kind.UMA ? "memory shared with the processor" : "memory of its own";
    NEED(can_say_it());
    const int processor = !before && GetModuleHandleA("wxe-vulkan.dll");
    const int same = processor ? 0 : as_named();
    NEED(same >= 0);
    if (processor) say("the card made no device, the processor draws");
    NEED(!processor);
    if (!same) say("DXGI names \"%s\" %04x:%04x, but vkd3d did not find it", name, about.VendorId, about.DeviceId);
    use_card(same ? name : "unknown", same ? about.VendorId : 0, same ? about.DeviceId : 0, memory);

    const D3D12_COMMAND_QUEUE_DESC q = {.Type = D3D12_COMMAND_LIST_TYPE_DIRECT};
    TRY(ID3D12Device_CreateCommandQueue(device, &q, &IID_ID3D12CommandQueue, (void **)&queue));
    TRY(ID3D12Device_CreateCommandAllocator(device, q.Type, &IID_ID3D12CommandAllocator, (void **)&allocator));
    TRY(ID3D12Device_CreateCommandList(device, 0, q.Type, allocator, NULL, &IID_ID3D12GraphicsCommandList, (void **)&list));
    TRY(ID3D12GraphicsCommandList_Close(list));
    TRY(ID3D12Device_CreateFence(device, 0, 0, &IID_ID3D12Fence, (void **)&fence));
    NEED(done = CreateEventW(NULL, FALSE, FALSE, NULL));

    IDXGISwapChain1 *first;
    const DXGI_SWAP_CHAIN_DESC1 s = {.Width = WIDTH, .Height = HEIGHT, .Format = DXGI_FORMAT_R8G8B8A8_UNORM, .SampleDesc = {1, 0},
        .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = BUFFERS, .SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD};
    TRY(IDXGIFactory4_CreateSwapChainForHwnd(factory, (IUnknown *)queue, window, &s, NULL, NULL, &first));
    TRY(IDXGISwapChain1_QueryInterface(first, &IID_IDXGISwapChain3, (void **)&chain));
    IDXGISwapChain1_Release(first), IDXGIFactory4_Release(factory);

    const D3D12_DESCRIPTOR_HEAP_DESC h = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV, .NumDescriptors = BUFFERS + 1};
    const D3D12_DESCRIPTOR_HEAP_DESC z = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV, .NumDescriptors = 1};
    TRY(ID3D12Device_CreateDescriptorHeap(device, &h, &IID_ID3D12DescriptorHeap, (void **)&targets));
    TRY(ID3D12Device_CreateDescriptorHeap(device, &z, &IID_ID3D12DescriptorHeap, (void **)&depths));
    step = ID3D12Device_GetDescriptorHandleIncrementSize(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    for (UINT i = 0; i < BUFFERS; i++) {
        TRY(IDXGISwapChain3_GetBuffer(chain, i, &IID_ID3D12Resource, (void **)&back[i]));
        ID3D12Device_CreateRenderTargetView(device, back[i], NULL, target(i));
    }
    NEED(resource(0, WIDTH, HEIGHT, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE, &depth));
    NEED(resource(0, WORK_SIDE, WORK_SIDE, DXGI_FORMAT_R32_UINT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE, &work));
    NEED(resource(1, (UINT64)ROW * HEIGHT, 1, DXGI_FORMAT_UNKNOWN, 0, D3D12_RESOURCE_STATE_COPY_DEST, &scene_copy));
    NEED(resource(1, WORK_SIDE * WORK_SIDE * 4, 1, DXGI_FORMAT_UNKNOWN, 0, D3D12_RESOURCE_STATE_COPY_DEST, &work_copy));
    ID3D12Device_CreateRenderTargetView(device, work, NULL, target(BUFFERS));
    ID3D12Device_CreateDepthStencilView(device, depth, NULL, ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(depths));

    const D3D12_ROOT_PARAMETER k = {.ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                                    .Constants = {.Num32BitValues = sizeof(Constants) / 4}};
    const D3D12_ROOT_SIGNATURE_DESC r = {.NumParameters = 1, .pParameters = &k};
    ID3DBlob *packed, *errors = NULL;
    TRY(serialize(&r, D3D_ROOT_SIGNATURE_VERSION_1, &packed, &errors));
    TRY(ID3D12Device_CreateRootSignature(device, 0, ID3D10Blob_GetBufferPointer(packed), ID3D10Blob_GetBufferSize(packed),
                                         &IID_ID3D12RootSignature, (void **)&numbers));
    ID3D10Blob_Release(packed);
    NEED(pipeline("corner", "cube", DXGI_FORMAT_R8G8B8A8_UNORM, 1, &cubes));
    NEED(pipeline("whole", "work", DXGI_FORMAT_R32_UINT, 0, &chained));
    return 1;
}

static int begin(const Constants *k, LONG w, LONG h, ID3D12PipelineState *state) {
    const D3D12_VIEWPORT view = {0, 0, w, h, 0, 1};
    const D3D12_RECT all = {0, 0, w, h};
    TRY(ID3D12CommandAllocator_Reset(allocator));
    TRY(ID3D12GraphicsCommandList_Reset(list, allocator, state));
    ID3D12GraphicsCommandList_SetGraphicsRootSignature(list, numbers);
    ID3D12GraphicsCommandList_SetGraphicsRoot32BitConstants(list, 0, sizeof *k / 4, k, 0);
    ID3D12GraphicsCommandList_RSSetViewports(list, 1, &view);
    ID3D12GraphicsCommandList_RSSetScissorRects(list, 1, &all);
    ID3D12GraphicsCommandList_IASetPrimitiveTopology(list, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    return 1;
}
static void change(ID3D12Resource *what, D3D12_RESOURCE_STATES from, D3D12_RESOURCE_STATES to) {
    const D3D12_RESOURCE_BARRIER b = {.Transition = {what, 0, from, to}};
    ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &b);
}
static void copy(ID3D12Resource *from, ID3D12Resource *to, UINT w, UINT h, UINT row, DXGI_FORMAT format) {
    const D3D12_TEXTURE_COPY_LOCATION a = {.pResource = from, .Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
    const D3D12_TEXTURE_COPY_LOCATION b = {.pResource = to, .Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                                           .PlacedFootprint = {0, {format, w, h, 1, row}}};
    ID3D12GraphicsCommandList_CopyTextureRegion(list, &b, 0, 0, 0, &a, NULL);
}
static int finish(int show) {
    TRY(ID3D12GraphicsCommandList_Close(list));
    ID3D12CommandQueue_ExecuteCommandLists(queue, 1, (ID3D12CommandList **)&list);
    if (show) TRY(IDXGISwapChain3_Present(chain, 0, 0));
    TRY(ID3D12CommandQueue_Signal(queue, fence, ++value));
    TRY(ID3D12Fence_SetEventOnCompletion(fence, value, done));
    NEED(WaitForSingleObject(done, 20000) == WAIT_OBJECT_0);
    TRY(ID3D12Device_GetDeviceRemovedReason(device));
    return 1;
}
static int fetch(ID3D12Resource *from, UINT w, UINT h, UINT row, uint32_t *pixels) {
    char *at;
    const D3D12_RANGE none = {0, 0};
    TRY(ID3D12Resource_Map(from, 0, NULL, (void **)&at));
    for (UINT y = 0; y < h; y++) memcpy(pixels + y * w, at + y * row, w * 4);
    ID3D12Resource_Unmap(from, 0, &none);
    return 1;
}

int api_scene(float angle, uint32_t *pixels, int show) {
    const Constants k = constants(angle, 0);
    const float ground[4] = {0.05f, 0.1f, 0.2f, 1};
    const UINT i = IDXGISwapChain3_GetCurrentBackBufferIndex(chain);
    const D3D12_CPU_DESCRIPTOR_HANDLE to = target(i), deep = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(depths);
    NEED(begin(&k, WIDTH, HEIGHT, cubes));
    change(back[i], D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12GraphicsCommandList_OMSetRenderTargets(list, 1, &to, FALSE, &deep);
    ID3D12GraphicsCommandList_ClearRenderTargetView(list, to, ground, 0, NULL);
    ID3D12GraphicsCommandList_ClearDepthStencilView(list, deep, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, NULL);
    ID3D12GraphicsCommandList_DrawInstanced(list, CORNERS, CUBES, 0, 0);
    if (pixels) {
        change(back[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        copy(back[i], scene_copy, WIDTH, HEIGHT, ROW, DXGI_FORMAT_R8G8B8A8_UNORM);
    }
    change(back[i], pixels ? D3D12_RESOURCE_STATE_COPY_SOURCE : D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT);
    NEED(finish(show));
    return pixels ? fetch(scene_copy, WIDTH, HEIGHT, ROW, pixels) : 1;
}

int api_work(uint32_t rounds, uint32_t seed, uint32_t *pixels) {
    const Constants k = {.rounds = rounds, .seed = seed};
    const D3D12_CPU_DESCRIPTOR_HANDLE to = target(BUFFERS);
    NEED(begin(&k, WORK_SIDE, WORK_SIDE, chained));
    change(work, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12GraphicsCommandList_OMSetRenderTargets(list, 1, &to, FALSE, NULL);
    ID3D12GraphicsCommandList_DrawInstanced(list, 3, 1, 0, 0);
    change(work, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
    if (pixels) copy(work, work_copy, WORK_SIDE, WORK_SIDE, WORK_SIDE * 4, DXGI_FORMAT_R32_UINT);
    NEED(finish(0));
    return pixels ? fetch(work_copy, WORK_SIDE, WORK_SIDE, WORK_SIDE * 4, pixels) : 1;
}

void api_end(void) {
    for (int i = 0; i < BUFFERS; i++) if (back[i]) ID3D12Resource_Release(back[i]);
    if (chain) IDXGISwapChain3_Release(chain);
}
