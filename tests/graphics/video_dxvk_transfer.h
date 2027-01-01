// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
#include <string.h>

// The child supplies synthetic NV12 via an inherited section. Neither the
// transfer nor the DXVK staging copy is evidence of a hardware decode.
static int transfer_probe(ID3D11Device *device, ID3D11VideoDecoderOutputView *view) {
    enum { WIDTH = 128, HEIGHT = 96, ROWS = HEIGHT + HEIGHT / 2, BYTES = WIDTH * ROWS };
    _Static_assert(sizeof avc_nv12 == BYTES, "expected tightly packed 128x96 NV12");
    SECURITY_ATTRIBUTES inherit = { sizeof inherit, NULL, TRUE };
    STARTUPINFOA start = { .cb = sizeof start };
    PROCESS_INFORMATION child = {0};
    HANDLE section = NULL;
    unsigned char *pixels = NULL;
    ID3D11DeviceContext *context = NULL;
    ID3D11Resource *source = NULL;
    ID3D11Texture2D *staging = NULL;
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC output = {0};
    D3D11_TEXTURE2D_DESC desc = {
        .Width = WIDTH, .Height = HEIGHT, .MipLevels = 1, .ArraySize = 2,
        .Format = DXGI_FORMAT_NV12, .SampleDesc = {1, 0},
        .Usage = D3D11_USAGE_STAGING, .CPUAccessFlags = D3D11_CPU_ACCESS_READ,
    };
    int result = 1;
    char path[MAX_PATH], line[MAX_PATH + 64];
    DWORD length = GetModuleFileNameA(NULL, path, sizeof path);
    REQUIRE(length && length < sizeof path);
    while (length && path[length - 1] != '\\' && path[length - 1] != '/') --length;
    REQUIRE(length && length + sizeof "graphics-video.exe" <= sizeof path);
    memcpy(path + length, "graphics-video.exe", sizeof "graphics-video.exe");

    section = CreateFileMappingA(INVALID_HANDLE_VALUE, &inherit, PAGE_READWRITE, 0, BYTES, NULL);
    REQUIRE(section);
    pixels = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, BYTES);
    REQUIRE(pixels);
    // Make even an unwritten zero in the reference distinguishable.
    for (UINT i = 0; i < BYTES; ++i) pixels[i] = (unsigned char)~avc_nv12[i];
    int n = snprintf(line, sizeof line, "\"%s\" /video-nv12-model %llu",
                     path, (unsigned long long)(uintptr_t)section);
    REQUIRE(n > 0 && (size_t)n < sizeof line);
    REQUIRE(CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child));
    DWORD wait = WaitForSingleObject(child.hProcess, 60000);
    if (wait != WAIT_OBJECT_0) {
        TerminateProcess(child.hProcess, 1);
        printf("VIDEO DXVK service wait=%lu decoded=0\n", (unsigned long)wait);
        goto done;
    }
    DWORD status = 1;
    REQUIRE(GetExitCodeProcess(child.hProcess, &status) && status == 0);
    REQUIRE(!memcmp(pixels, avc_nv12, BYTES));

    ID3D11VideoDecoderOutputView_GetDesc(view, &output);
    REQUIRE(output.ViewDimension == D3D11_VDOV_DIMENSION_TEXTURE2D &&
            output.Texture2D.ArraySlice == 1);
    ID3D11VideoDecoderOutputView_GetResource(view, &source);
    ID3D11Device_GetImmediateContext(device, &context);
    REQUIRE(context && source);
    EXPECT(ID3D11Device_CreateTexture2D(device, &desc, NULL, &staging), S_OK);
    REQUIRE(staging);
    EXPECT(upload_nv12(context, view, pixels, WIDTH, BYTES), S_OK);
    ID3D11Resource *copy = (ID3D11Resource *)staging;
    ID3D11DeviceContext_CopyResource(context, copy, source);
    D3D11_MAPPED_SUBRESOURCE map = {0};
    EXPECT(ID3D11DeviceContext_Map(context, copy, 1, D3D11_MAP_READ, 0, &map), S_OK);
    UINT row = 0;
    if (map.pData && map.RowPitch >= WIDTH) {
        for (; row < ROWS; ++row) {
            const unsigned char *actual = (const unsigned char *)map.pData + (size_t)row * map.RowPitch;
            if (memcmp(actual, avc_nv12 + row * WIDTH, WIDTH)) break;
        }
    }
    ID3D11DeviceContext_Unmap(context, copy, 1);
    REQUIRE(row == ROWS);
    result = 0;
done:
    if (staging) ID3D11Texture2D_Release(staging);
    if (context) ID3D11DeviceContext_Release(context);
    if (source) ID3D11Resource_Release(source);
    if (child.hThread) CloseHandle(child.hThread);
    if (child.hProcess) CloseHandle(child.hProcess);
    if (pixels) UnmapViewOfFile(pixels);
    if (section) CloseHandle(section);
    return result;
}
