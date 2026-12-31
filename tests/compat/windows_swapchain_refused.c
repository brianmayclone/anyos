// SPDX-License-Identifier: MIT
// A window without a client area takes no picture. The flip model keeps such a
// picture all the same: the next one may only bring a changed rectangle, and
// everything around that is from the one before. The refused picture counts once,
// and the program may go on after it. Exit code 0, or the failed line.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include <stdio.h>

#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
enum { SIDE = 200, PART = 20 };
static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGISwapChain1 *chain;

static void pump(void) {
    MSG m;
    for (DWORD t = GetTickCount(); GetTickCount() - t < 300; Sleep(5))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
static void fill(float r, float g, float b) {
    ID3D11Texture2D *back;
    ID3D11RenderTargetView *view;
    CHECK(SUCCEEDED(IDXGISwapChain1_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back)));
    CHECK(SUCCEEDED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &view)));
    const float color[4] = {r, g, b, 1};
    ID3D11DeviceContext_ClearRenderTargetView(context, view, color);
    ID3D11RenderTargetView_Release(view);
    ID3D11Texture2D_Release(back);
}
static COLORREF pixel(HWND window, int x, int y) {
    HDC dc = GetDC(window);
    COLORREF color = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    return color;
}

int main(void) {
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"Refused"};
    CHECK(RegisterClassW(&c));
    HWND window = CreateWindowExW(0, c.lpszClassName, L"Refused", WS_POPUP | WS_VISIBLE, 100, 80, SIDE, SIDE, NULL, NULL,
                                  c.hInstance, NULL);
    CHECK(window);
    pump();
    CHECK(SUCCEEDED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL,
                                      &context)));
    IDXGIDevice *own;
    IDXGIAdapter *adapter;
    IDXGIFactory2 *factory;
    CHECK(SUCCEEDED(ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&own)));
    CHECK(SUCCEEDED(IDXGIDevice_GetAdapter(own, &adapter)));
    CHECK(SUCCEEDED(IDXGIAdapter_GetParent(adapter, &IID_IDXGIFactory2, (void **)&factory)));
    DXGI_SWAP_CHAIN_DESC1 d = {.Width = SIDE, .Height = SIDE, .Format = DXGI_FORMAT_B8G8R8A8_UNORM, .SampleDesc = {.Count = 1},
                               .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 2,
                               .SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                               .Flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT};
    CHECK(SUCCEEDED(IDXGIFactory2_CreateSwapChainForHwnd(factory, (IUnknown *)device, window, &d, NULL, NULL, &chain)));

    IDXGISwapChain2 *second;
    CHECK(SUCCEEDED(IDXGISwapChain1_QueryInterface(chain, &IID_IDXGISwapChain2, (void **)&second)));
    HANDLE next = IDXGISwapChain2_GetFrameLatencyWaitableObject(second);
    CHECK(next);
    while (WaitForSingleObject(next, 0) == WAIT_OBJECT_0) {}
    UINT before, after;
    CHECK(SUCCEEDED(IDXGISwapChain1_GetLastPresentCount(chain, &before)));

    MoveWindow(window, 100, 80, 0, 0, FALSE);
    pump();
    RECT client;
    CHECK(GetClientRect(window, &client) && client.right == 0);
    fill(0, 1, 0);
    /* Current WXE result for a zero-width window. Native Windows behavior is unverified. */
    CHECK(IDXGISwapChain1_Present(chain, 0, 0) == DXGI_ERROR_INVALID_CALL);
    CHECK(SUCCEEDED(IDXGISwapChain1_GetLastPresentCount(chain, &after)) && after == before + 1);
    CHECK(WaitForSingleObject(next, 1000) == WAIT_OBJECT_0 && WaitForSingleObject(next, 0) == WAIT_TIMEOUT);
    MoveWindow(window, 100, 80, SIDE, SIDE, FALSE);
    pump();
    fill(1, 0, 0);
    RECT part = {0, 0, PART, PART};
    DXGI_PRESENT_PARAMETERS changed = {.DirtyRectsCount = 1, .pDirtyRects = &part};
    CHECK(SUCCEEDED(IDXGISwapChain1_Present1(chain, 0, 0, &changed)));
    CHECK(pixel(window, PART / 2, PART / 2) == RGB(255, 0, 0));
    CHECK(pixel(window, SIDE / 2, SIDE / 2) == RGB(0, 255, 0));
    DestroyWindow(window);
    return 0;
}
