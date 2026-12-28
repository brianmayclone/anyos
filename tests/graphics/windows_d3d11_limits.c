// SPDX-License-Identifier: MIT
// What happens at the limits of a Direct3D 11 program:
//   full   asks for buffers until none is left. The answer has to be
//          E_OUTOFMEMORY, and after giving them back there is room again.
//   quit   ends in the middle of its work, without giving anything back.
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <string.h>

#define CHECK(x) do { if (!(x)) { printf("D3D11LIMIT failed in line %d, error %08lx\n", __LINE__, (unsigned long)hr); return 1; } } while (0)
enum { PIECE = 64 << 20, MOST = 128 };

int main(int count, char **words) {
    setvbuf(stdout, NULL, _IONBF, 0);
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
            printf("D3D11LIMIT quits with %d MiB\n", n * 64);
            TerminateProcess(GetCurrentProcess(), 0);
        }
        printf("D3D11LIMIT round %d: %d MiB, then %08lx\n", round, n * 64, (unsigned long)hr);
        CHECK(n && n < MOST && hr == E_OUTOFMEMORY);
        while (n--) ID3D11Buffer_Release(held[n]);
        ID3D11DeviceContext_ClearState(c);
        ID3D11DeviceContext_Flush(c);
    }
    puts("D3D11LIMIT PASS");
    return 0;
}
