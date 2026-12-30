// SPDX-License-Identifier: MIT
// The monitor of the first DXGI adapter and its display modes. Games offer no
// other resolution than 1024 x 768 without it. Exit 0 means passed, other
// codes name the failed step.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dxgi1_6.h>
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define FORMAT DXGI_FORMAT_R8G8B8A8_UNORM

int main(void) {
    IDXGIFactory1 *factory;
    IDXGIAdapter1 *adapter, *next;
    IDXGIOutput *output, *none;
    CHECK(1, !CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory) && !IDXGIFactory1_EnumAdapters1(factory, 0, &adapter));
    CHECK(2, !IDXGIAdapter1_EnumOutputs(adapter, 0, &output));
    CHECK(3, IDXGIAdapter1_EnumOutputs(adapter, 1, &none) == DXGI_ERROR_NOT_FOUND && !none);
    // The monitor is on no other adapter.
    for (UINT i = 1; !IDXGIFactory1_EnumAdapters1(factory, i, &next); ++i) {
        CHECK(4, IDXGIAdapter1_EnumOutputs(next, 0, &none) == DXGI_ERROR_NOT_FOUND);
        IDXGIAdapter1_Release(next);
    }
    DXGI_OUTPUT_DESC desc;
    MONITORINFOEXW monitor = {.cbSize = sizeof monitor};
    CHECK(5, !IDXGIOutput_GetDesc(output, &desc) && desc.AttachedToDesktop && desc.Rotation == DXGI_MODE_ROTATION_IDENTITY);
    CHECK(6, GetMonitorInfoW(desc.Monitor, (MONITORINFO *)&monitor) && !lstrcmpW(monitor.szDevice, desc.DeviceName));
    CHECK(7, EqualRect(&monitor.rcMonitor, &desc.DesktopCoordinates));

    DEVMODEW desktop = {.dmSize = sizeof desktop};
    CHECK(10, EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &desktop));
    static DXGI_MODE_DESC modes[256];
    UINT count = 0, all, few = 1, found = 0;
    CHECK(11, !IDXGIOutput_GetDisplayModeList(output, FORMAT, 0, &count, NULL) && count > 1 && count <= 256);
    all = count;
    CHECK(12, !IDXGIOutput_GetDisplayModeList(output, FORMAT, 0, &all, modes) && all == count);
    for (UINT i = 0; i < count; ++i) {
        CHECK(13, modes[i].Format == FORMAT && modes[i].RefreshRate.Numerator && modes[i].RefreshRate.Denominator);
        found |= modes[i].Width == desktop.dmPelsWidth && modes[i].Height == desktop.dmPelsHeight;
    }
    CHECK(14, found);
    CHECK(15, IDXGIOutput_GetDisplayModeList(output, FORMAT, 0, &few, modes) == DXGI_ERROR_MORE_DATA);
    CHECK(16, !IDXGIOutput_GetDisplayModeList(output, DXGI_FORMAT_BC1_UNORM, 0, &all, NULL) && !all);

    DXGI_MODE_DESC want = {.Width = 810, .Height = 590, .Format = FORMAT}, best;
    CHECK(20, !IDXGIOutput_FindClosestMatchingMode(output, &want, &best, NULL) && best.Width == 800 && best.Height == 600);
    want.Width = want.Height = 0;
    CHECK(21, !IDXGIOutput_FindClosestMatchingMode(output, &want, &best, NULL) && best.Width == desktop.dmPelsWidth);
    want.Width = 800;
    CHECK(22, IDXGIOutput_FindClosestMatchingMode(output, &want, &best, NULL) == DXGI_ERROR_INVALID_CALL);

    // Threads that pace their frames with it must really wait.
    DWORD start = GetTickCount();
    for (int i = 0; i < 30; ++i) CHECK(25, !IDXGIOutput_WaitForVBlank(output));
    start = GetTickCount() - start;
    CHECK(26, start > 24000 / desktop.dmDisplayFrequency && start < 5000);

    IDXGIOutput6 *six;
    IDXGIOutputDuplication *copy;
    DXGI_OUTPUT_DESC1 desc1;
    CHECK(30, !IDXGIOutput_QueryInterface(output, &IID_IDXGIOutput6, (void **)&six));
    CHECK(31, !IDXGIOutput6_GetDesc1(six, &desc1) && desc1.Monitor == desc.Monitor && desc1.BitsPerColor == 8);
    // Pictures of the screen are only for programs that ask the user.
    CHECK(32, FAILED(IDXGIOutput6_DuplicateOutput(six, (IUnknown *)factory, &copy)) && !copy);
    IDXGIOutput6_Release(six);

    // The monitor keeps its adapter alive.
    IDXGIAdapter *parent;
    IDXGIAdapter1_Release(adapter);
    IDXGIFactory1_Release(factory);
    CHECK(40, !IDXGIOutput_GetParent(output, &IID_IDXGIAdapter, (void **)&parent) && parent == (IDXGIAdapter *)adapter);
    IDXGIAdapter_Release(parent);
    CHECK(41, !IDXGIOutput_Release(output));
    return 0;
}
