// SPDX-License-Identifier: MIT
// Direct3D 12 without a window: clears a target on a queue, copies it to a
// buffer behind a fence and checks the pixels.
// Optional argument: 1 (default), 2 or 4 samples per pixel.
// Exit 20 means no device, 21 unsupported sample count, 22 bad argument.
// Other nonzero codes identify the failed step.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <windows.h>
#include <d3d12.h>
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

int main(int argc, char **argv) {
    UINT samples = 1;
    if (argc > 1) {
        if (argc != 2 || !argv[1][0] || argv[1][1]) return 22;
        samples = argv[1][0] - '0';
        if (samples != 1 && samples != 2 && samples != 4) return 22;
    }
    enum { SIZE = 64, PITCH = 256 };
    HMODULE module = LoadLibraryA("d3d12.dll");
    PFN_D3D12_CREATE_DEVICE create = module ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(module, "D3D12CreateDevice") : NULL;
    if (!create) return 20;
    ID3D12Device *device;
    HRESULT made = create(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device);
    if (FAILED(made)) return report(20, made);

    const DXGI_FORMAT format = DXGI_FORMAT_R8G8B8A8_UNORM;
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
    D3D12_RESOURCE_DESC image = {.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D, .Width = SIZE, .Height = SIZE,
        .DepthOrArraySize = 1, .MipLevels = 1, .Format = format, .SampleDesc = {samples, 0},
        .Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET};
    const D3D12_CLEAR_VALUE clear = {.Format = image.Format, .Color = {1, 0, 0.2f, 1}};
    TRY(5, ID3D12Device_CreateCommittedResource(device, &local, 0, &image, D3D12_RESOURCE_STATE_RENDER_TARGET, &clear,
                                                &IID_ID3D12Resource, (void **)&target));
    ID3D12Resource *resolved = NULL;
    if (samples > 1) {
        D3D12_RESOURCE_DESC single = image;
        single.SampleDesc.Count = 1;
        TRY(16, ID3D12Device_CreateCommittedResource(device, &local, 0, &single, D3D12_RESOURCE_STATE_RESOLVE_DEST,
                                                     NULL, &IID_ID3D12Resource, (void **)&resolved));
    }
    D3D12_RESOURCE_DESC memory = {.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER, .Width = PITCH * SIZE, .Height = 1,
        .DepthOrArraySize = 1, .MipLevels = 1, .SampleDesc = {1, 0}, .Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    TRY(6, ID3D12Device_CreateCommittedResource(device, &readback, 0, &memory, D3D12_RESOURCE_STATE_COPY_DEST, NULL,
                                                &IID_ID3D12Resource, (void **)&buffer));

    D3D12_CPU_DESCRIPTOR_HANDLE view = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
    ID3D12Device_CreateRenderTargetView(device, target, NULL, view);
    ID3D12GraphicsCommandList_ClearRenderTargetView(list, view, clear.Color, 0, NULL);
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
        .PlacedFootprint = {0, {image.Format, SIZE, SIZE, 1, PITCH}}};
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
    for (int i = 0; i < SIZE; ++i)
        if (*(const DWORD *)(pixels + i * PITCH + i * 4) != 0xff3300ff) return report(13, *(const DWORD *)(pixels + i * PITCH + i * 4));
    ID3D12Resource_Unmap(buffer, 0, NULL);
    if (resolved) ID3D12Resource_Release(resolved);
    ID3D12Fence_Release(fence), ID3D12Resource_Release(buffer), ID3D12Resource_Release(target);
    ID3D12DescriptorHeap_Release(heap), ID3D12GraphicsCommandList_Release(list);
    ID3D12CommandAllocator_Release(allocator), ID3D12CommandQueue_Release(queue);
    return ID3D12Device_Release(device) ? 14 : 0;
}
