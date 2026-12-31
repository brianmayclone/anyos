// SPDX-License-Identifier: MIT
// SetFullscreenState and ResizeTarget: the window covers the monitor without a
// frame, a resize from its procedure works, and the old window comes back.
// Exits with 0 or a line number.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
static IDXGISwapChain *chain;
static int resized;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_SIZE && chain && LOWORD(l)) {
        CHECK(SUCCEEDED(IDXGISwapChain_ResizeBuffers(chain, 0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH)));
        ++resized;
    }
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
static void client(HWND h, int w, int height) {
    RECT r;
    pump();
    CHECK(GetClientRect(h, &r));
    if (r.right != w || r.bottom != height) printf("client %ldx%ld, not %dx%d\n", r.right, r.bottom, w, height);
    CHECK(r.right == w && r.bottom == height);
    DXGI_SWAP_CHAIN_DESC d;
    CHECK(SUCCEEDED(IDXGISwapChain_GetDesc(chain, &d)));
    printf("frame %ux%u, client %ldx%ld, resized %d\n", d.BufferDesc.Width, d.BufferDesc.Height, r.right, r.bottom, resized);
    CHECK((int)d.BufferDesc.Width == w && (int)d.BufferDesc.Height == height);
    CHECK(SUCCEEDED(IDXGISwapChain_Present(chain, 0, 0)));
}
static void state(BOOL want) {
    BOOL full = !want;
    DXGI_SWAP_CHAIN_DESC d;
    CHECK(SUCCEEDED(IDXGISwapChain_GetFullscreenState(chain, &full, NULL)) && full == want);
    CHECK(SUCCEEDED(IDXGISwapChain_GetDesc(chain, &d)) && d.Windowed == !want);
    // The monitor is told only in full screen, the window is always on it.
    IDXGIOutput *monitor = NULL, *under = NULL;
    DXGI_OUTPUT_DESC there;
    CHECK(SUCCEEDED(IDXGISwapChain_GetFullscreenState(chain, NULL, &monitor)) && !monitor == !want);
    if (monitor) IDXGIOutput_Release(monitor);
    CHECK(SUCCEEDED(IDXGISwapChain_GetContainingOutput(chain, &under)) && SUCCEEDED(IDXGIOutput_GetDesc(under, &there)));
    CHECK(there.Monitor == MonitorFromWindow(d.OutputWindow, 0) && !IDXGIOutput_Release(under));
}
static void desktop(int *w, int *h) {
    DEVMODEW m = {.dmSize = sizeof m};
    CHECK(EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &m));
    *w = m.dmPelsWidth;
    *h = m.dmPelsHeight;
}
int main(void) {
    int w, h, nw, nh;
    desktop(&w, &h);
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"SwapFull"};
    CHECK(RegisterClassW(&c));
    HWND window = CreateWindowExW(0, c.lpszClassName, L"Full", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 500, 400, NULL, NULL, c.hInstance, NULL);
    CHECK(window);
    ID3D11Device *device;
    ID3D11DeviceContext *context;
    for (int start = 0; start < 2; ++start) {
        RECT before, after;
        pump();
        CHECK(GetWindowRect(window, &before));
        DXGI_SWAP_CHAIN_DESC d = {.BufferDesc = {.Width = w, .Height = h, .Format = DXGI_FORMAT_R8G8B8A8_UNORM}, .SampleDesc = {.Count = 1},
                                  .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 1, .OutputWindow = window, .Windowed = !start, .Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH};
        CHECK(SUCCEEDED(D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, &chain, &device, NULL, &context)));
        state(start);
        if (!start) {
            CHECK(SUCCEEDED(IDXGISwapChain_SetFullscreenState(chain, TRUE, NULL)));
            state(TRUE);
            client(window, w, h);
            CHECK(resized > 0);
        }
        CHECK(!(GetWindowLongPtrW(window, GWL_STYLE) & WS_CAPTION));
        // Another mode covers the monitor as well.
        DEVMODEW other = {.dmSize = sizeof other};
        for (DWORD i = 0; (int)other.dmPelsWidth == w || other.dmPelsWidth < 641; ++i) CHECK(EnumDisplaySettingsW(NULL, i, &other));
        DXGI_MODE_DESC mode = {.Width = other.dmPelsWidth, .Height = other.dmPelsHeight};
        CHECK(SUCCEEDED(IDXGISwapChain_ResizeTarget(chain, &mode)));
        desktop(&nw, &nh);
        CHECK(nw == (int)mode.Width && nh == (int)mode.Height);
        client(window, nw, nh);
        CHECK(SUCCEEDED(IDXGISwapChain_SetFullscreenState(chain, FALSE, NULL)));
        state(FALSE);
        desktop(&nw, &nh);
        CHECK(nw == w && nh == h);
        CHECK((GetWindowLongPtrW(window, GWL_STYLE) & WS_CAPTION) == WS_CAPTION);
        CHECK(GetWindowRect(window, &after) && EqualRect(&before, &after));
        // In a window the client area gets the size.
        mode.Width = 640, mode.Height = 480;
        CHECK(SUCCEEDED(IDXGISwapChain_ResizeTarget(chain, &mode)));
        client(window, 640, 480);
        IDXGISwapChain *old = chain;
        chain = NULL;
        IDXGISwapChain_Release(old);
        ID3D11DeviceContext_Release(context);
        ID3D11Device_Release(device);
        CHECK(SetWindowPos(window, 0, before.left, before.top, before.right - before.left, before.bottom - before.top, SWP_NOZORDER));
    }
    DestroyWindow(window);
    return 0;
}
