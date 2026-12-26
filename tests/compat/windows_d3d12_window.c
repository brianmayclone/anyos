// SPDX-License-Identifier: MIT
// Direct3D 12 in a window: a swap chain on a command queue, every buffer in
// another colour, the pixels of the window after each frame, and a resize.
// Exits with 0, 20 without a provider, or the number of the failed step.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_5.h>
#include <stdio.h>
#define TRY(n, x) do { HRESULT hr = (x); if (FAILED(hr)) { printf("step %d failed with %08lx\n", n, hr); return n; } } while (0)
#define NEED(n, x) do { if (!(x)) { printf("step %d: %s\n", n, #x); return n; } } while (0)

enum { WIDTH = 320, HEIGHT = 200, BUFFERS = 3 };
static ID3D12Device *device;
static ID3D12CommandQueue *queue;
static ID3D12CommandAllocator *allocator;
static ID3D12GraphicsCommandList *list;
static ID3D12DescriptorHeap *heap;
static ID3D12Fence *fence;
static UINT64 value;
static HANDLE done;
static const float colors[BUFFERS + 1][4] = {{1, 0, 0, 1}, {0, 1, 0, 1}, {0, 0, 1, 1}, {1, 1, 0, 1}};
static const COLORREF seen[BUFFERS + 1] = {RGB(255, 0, 0), RGB(0, 255, 0), RGB(0, 0, 255), RGB(255, 255, 0)};

static HRESULT draw(IDXGISwapChain3 *chain, const float *color) {
    ID3D12Resource *buffer;
    HRESULT hr = IDXGISwapChain3_GetBuffer(chain, IDXGISwapChain3_GetCurrentBackBufferIndex(chain),
                                           &IID_ID3D12Resource, (void **)&buffer);
    if (FAILED(hr)) return hr;
    ID3D12CommandAllocator_Reset(allocator);
    ID3D12GraphicsCommandList_Reset(list, allocator, NULL);
    D3D12_RESOURCE_BARRIER barrier = {.Transition = {buffer, 0, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET}};
    ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &barrier);
    D3D12_CPU_DESCRIPTOR_HANDLE view = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
    ID3D12Device_CreateRenderTargetView(device, buffer, NULL, view);
    ID3D12GraphicsCommandList_ClearRenderTargetView(list, view, color, 0, NULL);
    barrier.Transition.StateBefore = D3D12_RESOURCE_STATE_RENDER_TARGET;
    barrier.Transition.StateAfter = D3D12_RESOURCE_STATE_PRESENT;
    ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &barrier);
    hr = ID3D12GraphicsCommandList_Close(list);
    if (FAILED(hr)) return hr;
    ID3D12CommandQueue_ExecuteCommandLists(queue, 1, (ID3D12CommandList **)&list);
    hr = IDXGISwapChain3_Present(chain, 1, 0);
    if (FAILED(hr)) return hr;
    ID3D12CommandQueue_Signal(queue, fence, ++value);
    ID3D12Fence_SetEventOnCompletion(fence, value, done);
    if (WaitForSingleObject(done, 20000)) return E_FAIL;
    ID3D12Resource_Release(buffer);
    return S_OK;
}
static COLORREF pixel(HWND window, int x, int y) {
    HDC dc = GetDC(window);
    COLORREF color = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    return color;
}

int main(void) {
    HMODULE module = LoadLibraryA("d3d12.dll"), dxgi = LoadLibraryA("dxgi.dll");
    PFN_D3D12_CREATE_DEVICE create = module ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(module, "D3D12CreateDevice") : NULL;
    HRESULT (WINAPI *make)(UINT, REFIID, void **) = (void *)GetProcAddress(dxgi, "CreateDXGIFactory2");
    NEED(1, make);
    if (!create || FAILED(create(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device))) return 20;
    WNDCLASSA class = {.lpfnWndProc = DefWindowProcA, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "Queue"};
    RegisterClassA(&class);
    RECT area = {0, 0, WIDTH, HEIGHT};
    AdjustWindowRect(&area, WS_OVERLAPPEDWINDOW, FALSE);
    HWND window = CreateWindowA("Queue", "Direct3D 12", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, area.right - area.left,
                                area.bottom - area.top, NULL, NULL, class.hInstance, NULL);
    NEED(2, window);

    const D3D12_COMMAND_QUEUE_DESC direct = {.Type = D3D12_COMMAND_LIST_TYPE_DIRECT}, copies = {.Type = D3D12_COMMAND_LIST_TYPE_COPY};
    const D3D12_DESCRIPTOR_HEAP_DESC targets = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV, .NumDescriptors = 1};
    ID3D12CommandQueue *copier;
    TRY(3, ID3D12Device_CreateCommandQueue(device, &direct, &IID_ID3D12CommandQueue, (void **)&queue));
    TRY(3, ID3D12Device_CreateCommandQueue(device, &copies, &IID_ID3D12CommandQueue, (void **)&copier));
    TRY(3, ID3D12Device_CreateCommandAllocator(device, direct.Type, &IID_ID3D12CommandAllocator, (void **)&allocator));
    TRY(3, ID3D12Device_CreateCommandList(device, 0, direct.Type, allocator, NULL, &IID_ID3D12GraphicsCommandList, (void **)&list));
    TRY(3, ID3D12GraphicsCommandList_Close(list));
    TRY(3, ID3D12Device_CreateDescriptorHeap(device, &targets, &IID_ID3D12DescriptorHeap, (void **)&heap));
    TRY(3, ID3D12Device_CreateFence(device, 0, 0, &IID_ID3D12Fence, (void **)&fence));
    done = CreateEventW(NULL, FALSE, FALSE, NULL);

    IDXGIFactory4 *factory;
    TRY(4, make(0, &IID_IDXGIFactory4, (void **)&factory));
    IDXGISwapChain1 *first;
    DXGI_SWAP_CHAIN_DESC1 desc = {.Format = DXGI_FORMAT_R8G8B8A8_UNORM, .SampleDesc = {1, 0},
        .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = BUFFERS, .SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD};
    NEED(5, FAILED(IDXGIFactory4_CreateSwapChainForHwnd(factory, (IUnknown *)copier, window, &desc, NULL, NULL, &first)));
    NEED(5, FAILED(IDXGIFactory4_CreateSwapChainForHwnd(factory, (IUnknown *)device, window, &desc, NULL, NULL, &first)));
    TRY(6, IDXGIFactory4_CreateSwapChainForHwnd(factory, (IUnknown *)queue, window, &desc, NULL, NULL, &first));
    TRY(6, IDXGIFactory4_MakeWindowAssociation(factory, window, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES));
    HWND owner = NULL;
    TRY(6, IDXGIFactory4_GetWindowAssociation(factory, &owner));
    NEED(6, owner == window);
    IDXGISwapChain3 *chain;
    TRY(7, IDXGISwapChain1_QueryInterface(first, &IID_IDXGISwapChain3, (void **)&chain));
    IDXGISwapChain1_Release(first);
    ID3D12Device *same;
    TRY(7, IDXGISwapChain3_GetDevice(chain, &IID_ID3D12Device, (void **)&same));
    NEED(7, same == device);
    ID3D12Device_Release(same);
    TRY(8, IDXGISwapChain3_GetDesc1(chain, &desc));
    NEED(8, desc.Width == WIDTH && desc.Height == HEIGHT && desc.BufferCount == BUFFERS);

    // Two rounds, so a buffer that was shown is drawn again.
    for (UINT i = 0; i < 2 * BUFFERS; ++i) {
        NEED(9, IDXGISwapChain3_GetCurrentBackBufferIndex(chain) == i % BUFFERS);
        TRY(10, draw(chain, colors[(i + i / BUFFERS) % (BUFFERS + 1)]));
        COLORREF want = seen[(i + i / BUFFERS) % (BUFFERS + 1)];
        if (pixel(window, 5, 5) != want || pixel(window, WIDTH - 5, HEIGHT - 5) != want) {
            printf("frame %u shows %06lx, not %06lx\n", i, pixel(window, 5, 5), want);
            return 11;
        }
    }
    // A held buffer blocks a new size, a free chain takes it.
    ID3D12Resource *buffer;
    TRY(12, IDXGISwapChain3_GetBuffer(chain, 1, &IID_ID3D12Resource, (void **)&buffer));
    NEED(12, FAILED(IDXGISwapChain3_ResizeBuffers(chain, 2, 128, 64, DXGI_FORMAT_UNKNOWN, 0)));
    ID3D12Resource_Release(buffer);
    TRY(13, IDXGISwapChain3_ResizeBuffers(chain, 2, 128, 64, DXGI_FORMAT_UNKNOWN, 0));
    NEED(13, IDXGISwapChain3_GetCurrentBackBufferIndex(chain) == 0);
    TRY(14, IDXGISwapChain3_GetBuffer(chain, 1, &IID_ID3D12Resource, (void **)&buffer));
    D3D12_RESOURCE_DESC size = ID3D12Resource_GetDesc(buffer);
    NEED(14, size.Width == 128 && size.Height == 64 && size.Format == DXGI_FORMAT_R8G8B8A8_UNORM);
    ID3D12Resource_Release(buffer);
    TRY(15, draw(chain, colors[3]));
    NEED(16, pixel(window, WIDTH / 2, HEIGHT / 2) == seen[3]);
    UINT frames;
    TRY(17, IDXGISwapChain3_GetLastPresentCount(chain, &frames));
    NEED(17, frames == 2 * BUFFERS + 1);
    IDXGISwapChain3_Release(chain);
    IDXGIFactory4_Release(factory);
    ID3D12Fence_Release(fence), ID3D12DescriptorHeap_Release(heap), ID3D12GraphicsCommandList_Release(list);
    ID3D12CommandAllocator_Release(allocator), ID3D12CommandQueue_Release(copier), ID3D12CommandQueue_Release(queue);
    NEED(18, !ID3D12Device_Release(device)); // the chain gave everything back
    printf("Direct3D 12 frames reached the window\n");
    return 0;
}
