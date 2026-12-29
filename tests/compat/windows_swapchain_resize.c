// SPDX-License-Identifier: MIT
// A Direct3D 11 picture fills its window after ResizeBuffers, smaller and
// larger. Each picture is green with a red corner at the lower right end. A
// picture of the screen must show that corner at all four sizes. The argument
// says how many seconds each of them stays.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <stdlib.h>

#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGISwapChain *chain;
static HWND window;

static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
static void draw(DWORD ms) {
    for (DWORD t = GetTickCount(); GetTickCount() - t < ms;) {
        ID3D11Texture2D *back;
        ID3D11RenderTargetView *view;
        D3D11_TEXTURE2D_DESC d;
        CHECK(SUCCEEDED(IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back)));
        ID3D11Texture2D_GetDesc(back, &d);
        CHECK(SUCCEEDED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &view)));
        const float green[4] = {0, 1, 0, 1};
        ID3D11DeviceContext_ClearRenderTargetView(context, view, green);
        static UINT32 red[40 * 40];
        for (int i = 0; i < 1600; ++i) red[i] = 0xff0000ff;
        const D3D11_BOX box = {d.Width - 40, d.Height - 40, 0, d.Width, d.Height, 1};
        ID3D11DeviceContext_UpdateSubresource(context, (ID3D11Resource *)back, 0, &box, red, 160, 0);
        ID3D11RenderTargetView_Release(view);
        ID3D11Texture2D_Release(back);
        CHECK(SUCCEEDED(IDXGISwapChain_Present(chain, 1, 0)));
        pump();
    }
}
int main(int argc, char **argv) {
    const DWORD hold = argc > 1 ? (DWORD)atoi(argv[1]) * 1000 : 700;
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"SwapResize"};
    CHECK(RegisterClassW(&c));
    static const int sizes[][2] = {{640, 480}, {320, 240}, {800, 600}, {400, 300}};
    window = CreateWindowExW(0, c.lpszClassName, L"Swap", WS_POPUP | WS_VISIBLE, 100, 80, 640, 480, NULL, NULL, c.hInstance, NULL);
    CHECK(window);
    DXGI_SWAP_CHAIN_DESC d = {.BufferDesc = {.Width = 640, .Height = 480, .Format = DXGI_FORMAT_R8G8B8A8_UNORM}, .SampleDesc = {.Count = 1},
                              .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 1, .OutputWindow = window, .Windowed = TRUE};
    CHECK(SUCCEEDED(D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, &chain, &device, NULL, &context)));
    for (int i = 0; i < 4; ++i) {
        const int w = sizes[i][0], h = sizes[i][1];
        if (i) {
            CHECK(MoveWindow(window, 100, 80, w, h, TRUE));
            pump();
            CHECK(SUCCEEDED(IDXGISwapChain_ResizeBuffers(chain, 0, w, h, DXGI_FORMAT_UNKNOWN, 0)));
        }
        draw(hold);
        printf("%dx%d\n", w, h);
        fflush(stdout);
    }
    IDXGISwapChain_Release(chain);
    ID3D11DeviceContext_Release(context);
    ID3D11Device_Release(device);
    DestroyWindow(window);
    return 0;
}
