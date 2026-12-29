// SPDX-License-Identifier: MIT
// Reuse a dynamic vertex buffer before reading back its previous contents.
// Build for either PE width with MinGW, -O2 -fno-builtin-memcpy -ld3d11.
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <string.h>

enum { BYTES = 2 * 1024 * 1024, SLOTS = 4, BATCHES = 8 };
static DWORD source[SLOTS][BYTES / sizeof(DWORD)];

#define TRY(call) do { HRESULT hr = (call); if (FAILED(hr)) { \
    printf("UPLOAD line %d HRESULT %08lx\n", __LINE__, (unsigned long)hr); return 1; \
} } while (0)

int main(void) {
    ID3D11Device *device;
    ID3D11DeviceContext *ctx;
    ID3D11Buffer *dynamic, *copy[SLOTS];
    TRY(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                          D3D11_SDK_VERSION, &device, NULL, &ctx));
    D3D11_BUFFER_DESC desc = {.ByteWidth = BYTES, .Usage = D3D11_USAGE_DYNAMIC,
        .BindFlags = D3D11_BIND_VERTEX_BUFFER, .CPUAccessFlags = D3D11_CPU_ACCESS_WRITE};
    TRY(ID3D11Device_CreateBuffer(device, &desc, NULL, &dynamic));
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    for (int i = 0; i < SLOTS; ++i)
        TRY(ID3D11Device_CreateBuffer(device, &desc, NULL, &copy[i]));

    LARGE_INTEGER hz, start, end;
    LONGLONG ticks = 0;
    if (!QueryPerformanceFrequency(&hz) || hz.QuadPart <= 0) return 2;
    D3D11_MAPPED_SUBRESOURCE map;
    for (int batch = 0; batch < BATCHES; ++batch) {
        for (int i = 0; i < SLOTS; ++i) {
            DWORD serial = batch * SLOTS + i + 1;
            for (unsigned j = 0; j < BYTES / sizeof(DWORD); ++j)
                source[i][j] = (serial * 0x9e3779b9u) ^ (j * 0x01010101u);
        }
        for (int i = 0; i < SLOTS; ++i) {
            TRY(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)dynamic, 0, D3D11_MAP_WRITE_DISCARD, 0, &map));
            if (!QueryPerformanceCounter(&start)) return 2;
            memcpy(map.pData, source[i], BYTES);
            if (!QueryPerformanceCounter(&end) || end.QuadPart < start.QuadPart) return 2;
            ticks += end.QuadPart - start.QuadPart;
            ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)dynamic, 0);
            ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)copy[i], (ID3D11Resource *)dynamic);
        }
        // Defer all reads until the four distinct copies have been submitted.
        for (int i = 0; i < SLOTS; ++i) {
            TRY(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)copy[i], 0, D3D11_MAP_READ, 0, &map));
            int mismatch = memcmp(source[i], map.pData, BYTES);
            ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)copy[i], 0);
            if (mismatch) {
                printf("UPLOAD mismatch batch %d slot %d\n", batch, i);
                return 3;
            }
        }
    }
    for (int i = 0; i < SLOTS; ++i) ID3D11Buffer_Release(copy[i]);
    ID3D11Buffer_Release(dynamic);
    ID3D11DeviceContext_Release(ctx);
    ID3D11Device_Release(device);
    char result[160];
    snprintf(result, sizeof result, "UPLOAD PASS %u-bit %u x %u bytes memcpy %lld ticks at %lld Hz\n",
             (unsigned)(sizeof(void *) * 8), SLOTS * BATCHES, BYTES, ticks, hz.QuadPart);
    OutputDebugStringA(result);
    return 0;
}
