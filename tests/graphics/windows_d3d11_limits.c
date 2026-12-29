// SPDX-License-Identifier: MIT
// What happens at the limits of a Direct3D 11 program:
//   full   asks for buffers until none is left. The answer has to be
//          E_OUTOFMEMORY, and after giving them back there is room again.
//          After each round the same device must complete a fresh upload and readback.
//   quit   ends in the middle of its work, without giving anything back.
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

// Send each diagnostic as a single string even when the serial log is busy.
static void report(const char *format, ...) {
    char text[128];
    va_list args;
    va_start(args, format);
    vsnprintf(text, sizeof text, format, args);
    va_end(args);
    OutputDebugStringA(text);
}

#define CHECK(x) do { if (!(x)) { report("D3D11LIMIT failed in line %d, error %08lx\n", __LINE__, (unsigned long)hr); return 1; } } while (0)
enum { PIECE = 64 << 20, MOST = 128 };

// A successful allocation alone does not show that the queue still works.
static int recover(ID3D11Device *device, ID3D11DeviceContext *c, unsigned round) {
    HRESULT hr;
    ID3D11Buffer *upload, *readback;
    D3D11_BUFFER_DESC desc = {1 << 20, D3D11_USAGE_DYNAMIC, D3D11_BIND_VERTEX_BUFFER, D3D11_CPU_ACCESS_WRITE, 0, 0};
    CHECK(SUCCEEDED(hr = ID3D11Device_CreateBuffer(device, &desc, NULL, &upload)));
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    CHECK(SUCCEEDED(hr = ID3D11Device_CreateBuffer(device, &desc, NULL, &readback)));
    D3D11_MAPPED_SUBRESOURCE map;
    CHECK(SUCCEEDED(hr = ID3D11DeviceContext_Map(c, (void *)upload, 0, D3D11_MAP_WRITE_DISCARD, 0, &map)));
    const DWORD seed = (round + 1) * 0x9e3779b9u;
    for (UINT i = 0; i < desc.ByteWidth / sizeof(DWORD); ++i)
        ((DWORD *)map.pData)[i] = seed ^ i;
    ID3D11DeviceContext_Unmap(c, (void *)upload, 0);
    ID3D11DeviceContext_CopyResource(c, (void *)readback, (void *)upload);
    CHECK(SUCCEEDED(hr = ID3D11DeviceContext_Map(c, (void *)readback, 0, D3D11_MAP_READ, 0, &map)));
    UINT count = 0;
    while (count < desc.ByteWidth / sizeof(DWORD) && ((DWORD *)map.pData)[count] == (seed ^ count))
        ++count;
    ID3D11DeviceContext_Unmap(c, (void *)readback, 0);
    ID3D11Buffer_Release(readback);
    ID3D11Buffer_Release(upload);
    if (count != desc.ByteWidth / sizeof(DWORD)) {
        report("D3D11LIMIT mismatch round %u word %u\n", round, count);
        return 1;
    }
    report("D3D11LIMIT recovered round %u bytes %u\n", round, desc.ByteWidth);
    return 0;
}

int main(int count, char **words) {
    int quit = count > 1 && !strcmp(words[1], "quit");
    ID3D11Device *device;
    ID3D11DeviceContext *c;
    static ID3D11Buffer *held[MOST];
    HRESULT hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &c);
    CHECK(SUCCEEDED(hr));
    D3D11_BUFFER_DESC want = {PIECE, D3D11_USAGE_DYNAMIC, D3D11_BIND_VERTEX_BUFFER, D3D11_CPU_ACCESS_WRITE, 0, 0};
    D3D11_MAPPED_SUBRESOURCE seen;
    for (int round = 0; round < 3; round++) {
        int n = 0, most = quit ? 6 : MOST;
        for (; n < most; n++) {
            hr = ID3D11Device_CreateBuffer(device, &want, NULL, &held[n]);
            if (FAILED(hr)) break;
            hr = ID3D11DeviceContext_Map(c, (void *)held[n], 0, D3D11_MAP_WRITE_DISCARD, 0, &seen);
            if (FAILED(hr)) { ID3D11Buffer_Release(held[n]); break; }
            for (UINT at = 0; at < PIECE; at += 4096) ((volatile char *)seen.pData)[at] = (char)n;
            ID3D11DeviceContext_Unmap(c, (void *)held[n], 0);
        }
        if (quit) {
            D3D11_BUFFER_DESC target = {PIECE, D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER, 0, 0, 0};
            ID3D11Buffer *far_side;
            CHECK(n == most && SUCCEEDED(hr = ID3D11Device_CreateBuffer(device, &target, NULL, &far_side)));
            for (int i = 0; i < 60; i++) ID3D11DeviceContext_CopyResource(c, (void *)far_side, (void *)held[i % n]);
            ID3D11DeviceContext_Flush(c);
            report("D3D11LIMIT quits with %d MiB\n", n * 64);
            TerminateProcess(GetCurrentProcess(), 0);
        }
        report("D3D11LIMIT round %d: %d MiB, then %08lx\n", round, n * 64, (unsigned long)hr);
        CHECK(n && n < MOST && hr == E_OUTOFMEMORY);
        while (n--) ID3D11Buffer_Release(held[n]);
        ID3D11DeviceContext_ClearState(c);
        ID3D11DeviceContext_Flush(c);
        if (recover(device, c, round)) return 1;
    }
    ID3D11DeviceContext_Release(c);
    ID3D11Device_Release(device);
    report("D3D11LIMIT PASS\n");
    return 0;
}
