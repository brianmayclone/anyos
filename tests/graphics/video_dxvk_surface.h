// SPDX-License-Identifier: MIT
#pragma once
#include <string.h>

extern HRESULT upload_nv12(ID3D11DeviceContext *, ID3D11VideoDecoderOutputView *,
                           const unsigned char *, UINT pitch, size_t size);

static int surface_probe(ID3D11Device *device, ID3D11VideoDecoderOutputView *view) {
    enum { WIDTH = 128, HEIGHT = 96, ROWS = HEIGHT + HEIGHT / 2, PITCH = 160 };
    unsigned char pattern[2][ROWS][PITCH];
    ID3D11DeviceContext *context = NULL;
    ID3D11Resource *source = NULL;
    ID3D11Texture2D *staging = NULL;
    D3D11_TEXTURE2D_DESC desc = {
        .Width = WIDTH, .Height = HEIGHT, .MipLevels = 1, .ArraySize = 2,
        .Format = DXGI_FORMAT_NV12, .SampleDesc = {1, 0},
        .Usage = D3D11_USAGE_STAGING, .CPUAccessFlags = D3D11_CPU_ACCESS_READ,
    };
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC output = {0};
    int result = 1;
    ID3D11VideoDecoderOutputView_GetDesc(view, &output);
    REQUIRE(output.ViewDimension == D3D11_VDOV_DIMENSION_TEXTURE2D &&
            output.Texture2D.ArraySlice == 1);
    ID3D11VideoDecoderOutputView_GetResource(view, &source);
    ID3D11Device_GetImmediateContext(device, &context);
    REQUIRE(context && source);
    EXPECT(ID3D11Device_CreateTexture2D(device, &desc, NULL, &staging), S_OK);
    REQUIRE(staging);

    // Synthetic Y and interleaved UV with distinct layers, channels and padding.
    for (UINT layer = 0; layer < 2; ++layer) {
        for (UINT y = 0; y < ROWS; ++y) {
            for (UINT x = 0; x < PITCH; ++x) {
                UINT channel = y < HEIGHT ? 0 : (x & 1) ? 113 : 53;
                pattern[layer][y][x] = x < WIDTH
                    ? (unsigned char)(layer * 137 + y * 17 + x * 3 + channel) : 0xcd;
            }
        }
    }
    ID3D11DeviceContext_UpdateSubresource(context, source, 0, NULL, pattern[0],
                                          PITCH, sizeof pattern[0]);
    const unsigned char *data = &pattern[1][0][0];
    EXPECT(upload_nv12(context, view, data, WIDTH - 2, sizeof pattern[1]), E_INVALIDARG);
    EXPECT(upload_nv12(context, view, data, PITCH, (ROWS - 1) * PITCH + WIDTH - 1), E_INVALIDARG);
    EXPECT(upload_nv12(context, view, data, PITCH, sizeof pattern[1]), S_OK);

    ID3D11Resource *copy = (ID3D11Resource *)staging;
    ID3D11DeviceContext_CopyResource(context, copy, source);
    for (UINT layer = 0; layer < 2; ++layer) {
        D3D11_MAPPED_SUBRESOURCE map = {0};
        EXPECT(ID3D11DeviceContext_Map(context, copy, layer, D3D11_MAP_READ, 0, &map), S_OK);
        UINT row = 0;
        if (map.pData && map.RowPitch >= WIDTH) {
            for (; row < ROWS; ++row) {
                const unsigned char *actual = (const unsigned char *)map.pData +
                                              (size_t)row * map.RowPitch;
                if (memcmp(actual, pattern[layer][row], WIDTH)) break;
            }
        }
        ID3D11DeviceContext_Unmap(context, copy, layer);
        if (row != ROWS) {
            printf("VIDEO DXVK NV12 mismatch layer=%u row=%u decoded=0\n", layer, row);
            goto done;
        }
    }
    result = 0;
done:
    if (staging) ID3D11Texture2D_Release(staging);
    if (context) ID3D11DeviceContext_Release(context);
    if (source) ID3D11Resource_Release(source);
    return result;
}
