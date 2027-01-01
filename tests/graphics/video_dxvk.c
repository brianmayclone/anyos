// SPDX-License-Identifier: MIT
// Private DXVK decoder and COM ownership probe. No hardware decode.
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <stdio.h>

static const GUID h264_vld_nofgt = {
    0x1b81be68, 0xa0c7, 0x11d3, {0xb9, 0x84, 0, 0xc0, 0x4f, 0x2e, 0x73, 0xc5}
};

#define REQUIRE(expr) do { if (!(expr)) { \
    printf("VIDEO DXVK FAIL line %d %s decoded=0\n", __LINE__, #expr); \
    goto done; \
} } while (0)
#define EXPECT(call, expected) do { HRESULT hr_ = (call); if (hr_ != (expected)) { \
    printf("VIDEO DXVK FAIL line %d hr=%08lx decoded=0\n", __LINE__, (unsigned long)hr_); \
    goto done; \
} } while (0)

// The initial value must be cleared on every failed creation.
static int rejected(ID3D11VideoDevice *video, ID3D11Resource *resource,
                    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC desc) {
    ID3D11VideoDecoderOutputView *sentinel = (void *)&desc;
    ID3D11VideoDecoderOutputView *out = sentinel;
    HRESULT hr = ID3D11VideoDevice_CreateVideoDecoderOutputView(video, resource, &desc, &out);
    if (out && out != sentinel) ID3D11VideoDecoderOutputView_Release(out);
    return hr == E_INVALIDARG && !out;
}

#include "video_dxvk_submit.h"
#include "video_dxvk_surface.h"
#ifdef VIDEO_TRANSFER
#include "video_dxvk_transfer.h"
#endif

int main(void) {
    ID3D11Device *device = NULL, *owner = NULL;
    ID3D11VideoDevice *video = NULL;
    ID3D11Texture2D *texture = NULL;
    ID3D11Resource *resource = NULL;
    ID3D11VideoDecoderOutputView *view = NULL;
    ID3D11View *base = NULL;
    IUnknown *identity = NULL, *other = NULL;
    int result = 1;
    D3D11_TEXTURE2D_DESC tex = {
        .Width = 128, .Height = 96, .MipLevels = 1, .ArraySize = 2,
        .Format = DXGI_FORMAT_NV12, .SampleDesc = {1, 0},
        .Usage = D3D11_USAGE_DEFAULT, .BindFlags = D3D11_BIND_DECODER,
    };
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC desc = {
        .DecodeProfile = h264_vld_nofgt, .ViewDimension = D3D11_VDOV_DIMENSION_TEXTURE2D,
        .Texture2D = {.ArraySlice = 1},
    }, got = {0};

    EXPECT(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                            D3D11_SDK_VERSION, &device, NULL, NULL), S_OK);
    REQUIRE(device);
    EXPECT(ID3D11Device_QueryInterface(device, &IID_ID3D11VideoDevice, (void **)&video), S_OK);
    REQUIRE(video && ID3D11VideoDevice_GetVideoDecoderProfileCount(video) == 0);
    EXPECT(ID3D11Device_CreateTexture2D(device, &tex, NULL, &texture), S_OK);
    REQUIRE(texture);
    ID3D11Resource *source = (ID3D11Resource *)texture;
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC bad = desc;
    bad.Texture2D.ArraySlice = tex.ArraySize;
    REQUIRE(rejected(video, source, bad));
    bad = desc;
    bad.DecodeProfile.Data1 ^= 0x80000000u;
    REQUIRE(rejected(video, source, bad));
    EXPECT(ID3D11VideoDevice_CreateVideoDecoderOutputView(video, source, &desc, NULL), S_OK);
    EXPECT(ID3D11VideoDevice_CreateVideoDecoderOutputView(video, source, &desc, &view), S_OK);
    REQUIRE(view);
    REQUIRE(!surface_probe(device, view));
    puts("VIDEO DXVK NV12 layers=2 pitch=160 PASS decoded=0");
#ifdef VIDEO_TRANSFER
    REQUIRE(!transfer_probe(device, view));
    puts("VIDEO DXVK service NV12 bytes=18432 layer=1 PASS decoded=0");
#endif
    ID3D11VideoDecoderOutputView_GetDesc(view, &got);
    REQUIRE(IsEqualGUID(&got.DecodeProfile, &h264_vld_nofgt) &&
            got.ViewDimension == desc.ViewDimension && got.Texture2D.ArraySlice == 1);
    EXPECT(ID3D11VideoDecoderOutputView_QueryInterface(view, &IID_ID3D11View, (void **)&base), S_OK);
    REQUIRE(base);
    EXPECT(ID3D11VideoDecoderOutputView_QueryInterface(view, &IID_IUnknown, (void **)&identity), S_OK);
    EXPECT(ID3D11View_QueryInterface(base, &IID_IUnknown, (void **)&other), S_OK);
    REQUIRE(identity && identity == other);
    IUnknown_Release(other);
    other = NULL;
    IUnknown_Release(identity);
    identity = NULL;

    // Leave only the base view owning the texture and check both getters.
    ID3D11VideoDecoderOutputView_Release(view);
    view = NULL;
    ID3D11Texture2D_Release(texture);
    texture = NULL;
    ID3D11View_GetDevice(base, &owner);
    ID3D11View_GetResource(base, &resource);
    REQUIRE(owner == device && resource == source);
    ID3D11View_Release(base);
    base = NULL;
    D3D11_RESOURCE_DIMENSION dimension = D3D11_RESOURCE_DIMENSION_UNKNOWN;
    ID3D11Resource_GetType(resource, &dimension);
    REQUIRE(dimension == D3D11_RESOURCE_DIMENSION_TEXTURE2D);
    REQUIRE(ID3D11VideoDevice_GetVideoDecoderProfileCount(video) == 0);
    puts("VIDEO DXVK output view PASS decoded=0");
    REQUIRE(!decoder_probe(device, video, resource));
    result = 0;
done:
    if (other) IUnknown_Release(other);
    if (identity) IUnknown_Release(identity);
    if (base) ID3D11View_Release(base);
    if (view) ID3D11VideoDecoderOutputView_Release(view);
    if (resource) ID3D11Resource_Release(resource);
    if (texture) ID3D11Texture2D_Release(texture);
    if (owner) ID3D11Device_Release(owner);
    if (video) ID3D11VideoDevice_Release(video);
    if (device) ID3D11Device_Release(device);
    if (!result) puts("VIDEO DXVK AVC buffers PASS decoded=0");
    return result;
}
