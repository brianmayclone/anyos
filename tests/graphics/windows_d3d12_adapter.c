// SPDX-License-Identifier: MIT
// PE32+ WXE probe. Use a fresh factory so the test owns its adapter snapshot.
// Run with the normal driver and with the BROKEN_CARD fixture as the system ICD.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dxgi1_5.h>
#include <d3d12.h>
#include <stdio.h>

int main(void)
{
    HMODULE dxgi = LoadLibraryA("dxgi.dll");
    HMODULE d3d = LoadLibraryA("d3d12.dll");
    HRESULT (WINAPI *make)(REFIID, void **) = (void *)GetProcAddress(dxgi, "CreateDXGIFactory1");
    PFN_D3D12_CREATE_DEVICE create = (void *)GetProcAddress(d3d, "D3D12CreateDevice");
    IDXGIFactory1 *factory;
    IDXGIAdapter1 *adapter;
    DXGI_ADAPTER_DESC1 desc;
    ID3D12Device *device = NULL;

    if (!make || !create || FAILED(make(&IID_IDXGIFactory1, (void **)&factory)))
        return 1;
    HRESULT hr = IDXGIFactory1_EnumAdapters1(factory, 0, &adapter);
    IDXGIFactory1_Release(factory);
    if (FAILED(hr))
        return 2;
    hr = IDXGIAdapter1_GetDesc1(adapter, &desc);
    if (FAILED(hr)) {
        IDXGIAdapter1_Release(adapter);
        return 3;
    }
    printf("D3D12ADAPTER %04x:%04x luid %08lx:%08lx\n", desc.VendorId, desc.DeviceId,
            (unsigned long)desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart);
    hr = create((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device);
    ULONG device_refs = device ? ID3D12Device_Release(device) : 0;
    ULONG adapter_refs = IDXGIAdapter1_Release(adapter);
    printf("D3D12ADAPTER result %08lx device refs %lu adapter refs %lu\n",
            (unsigned long)hr, device_refs, adapter_refs);
    if (FAILED(hr) || !device || device_refs || adapter_refs)
        return 4;
    puts("D3D12ADAPTER PASS");
    return 0;
}
