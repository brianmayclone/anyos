// SPDX-License-Identifier: MIT
#pragma once
#include <string.h>
#include "dxva_fixture.h"

static const GUID no_encrypt = {
    0x1b81bed0, 0xa0c7, 0x11d3, {0xb9, 0x84, 0, 0xc0, 0x4f, 0x2e, 0x73, 0xc5}
};

enum trial { VALID_IDR, BAD_MATRIX, BAD_DESCRIPTOR };

static int submit_trial(ID3D11VideoContext *context, ID3D11VideoDecoder *decoder,
                        ID3D11VideoDecoderOutputView *view, enum trial trial) {
    // Exercise acquisition independently of the order in SubmitDecoderBuffers.
    static const struct {
        D3D11_VIDEO_DECODER_BUFFER_TYPE type;
        const unsigned char *data;
        UINT size;
    } parts[] = {
        {D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS, avc_picture, sizeof avc_picture},
        {D3D11_VIDEO_DECODER_BUFFER_INVERSE_QUANTIZATION_MATRIX, avc_matrix, sizeof avc_matrix},
        {D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL, avc_short, sizeof avc_short},
        {D3D11_VIDEO_DECODER_BUFFER_BITSTREAM, avc_bytes, sizeof avc_bytes},
    };
    D3D11_VIDEO_DECODER_BUFFER_DESC desc[4] = {0};
    int active = 0, held = -1, result = 1;
    EXPECT(ID3D11VideoContext_DecoderBeginFrame(context, decoder, view, 0, NULL), S_OK);
    active = 1;
    EXPECT(ID3D11VideoContext_DecoderBeginFrame(context, decoder, view, 0, NULL), E_INVALIDARG);
    EXPECT(ID3D11VideoContext_ReleaseDecoderBuffer(context, decoder, parts[0].type), E_INVALIDARG);
    for (int i = 3; i >= 0; --i) {
        UINT capacity = 0, extra = 0;
        void *data = NULL, *duplicate = NULL;
        EXPECT(ID3D11VideoContext_GetDecoderBuffer(context, decoder, parts[i].type,
                                                  &capacity, &data), S_OK);
        held = i;
        REQUIRE(data && capacity >= parts[i].size);
        EXPECT(ID3D11VideoContext_GetDecoderBuffer(context, decoder, parts[i].type,
                                                  &extra, &duplicate), E_INVALIDARG);
        memcpy(data, parts[i].data, parts[i].size);
        if (trial == BAD_MATRIX && i == 1) ((unsigned char *)data)[223] ^= 1;
        EXPECT(ID3D11VideoContext_ReleaseDecoderBuffer(context, decoder, parts[i].type), S_OK);
        held = -1;
        desc[i].BufferType = parts[i].type;
        desc[i].DataSize = parts[i].size;
    }
    if (trial == BAD_DESCRIPTOR) desc[2].BufferType = desc[0].BufferType;
    // The private provider reaches the missing service only after Rust import.
    EXPECT(ID3D11VideoContext_SubmitDecoderBuffers(context, decoder, 4, desc),
           trial == VALID_IDR ? E_NOTIMPL : E_INVALIDARG);
    result = 0;
done:
    if (held >= 0) ID3D11VideoContext_ReleaseDecoderBuffer(context, decoder, parts[held].type);
    if (active && ID3D11VideoContext_DecoderEndFrame(context, decoder) != S_OK) {
        puts("VIDEO DXVK EndFrame FAIL decoded=0");
        return 1;
    }
    return result;
}

static int decoder_probe(ID3D11Device *device, ID3D11VideoDevice *video, ID3D11Resource *resource) {
    ID3D11DeviceContext *immediate = NULL;
    ID3D11VideoContext *context = NULL;
    ID3D11VideoDecoder *decoder = NULL;
    ID3D11VideoDecoderOutputView *view = NULL;
    D3D11_VIDEO_DECODER_DESC desc = {
        .Guid = h264_vld_nofgt, .SampleWidth = 126, .SampleHeight = 94,
        .OutputFormat = DXGI_FORMAT_NV12,
    }, got = {0};
    D3D11_VIDEO_DECODER_CONFIG config = {0}, actual = {0};
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC output = {
        .DecodeProfile = h264_vld_nofgt, .ViewDimension = D3D11_VDOV_DIMENSION_TEXTURE2D,
        .Texture2D = {.ArraySlice = 0},
    };
    UINT count = 0;
    int result = 1;
    ID3D11Device_GetImmediateContext(device, &immediate);
    REQUIRE(immediate);
    EXPECT(ID3D11DeviceContext_QueryInterface(immediate, &IID_ID3D11VideoContext,
                                              (void **)&context), S_OK);
    REQUIRE(context);
    EXPECT(ID3D11VideoDevice_GetVideoDecoderConfigCount(video, &desc, &count), S_OK);
    REQUIRE(count > 0);
    EXPECT(ID3D11VideoDevice_GetVideoDecoderConfig(video, &desc, 0, &config), S_OK);
    REQUIRE(config.ConfigBitstreamRaw == 2 &&
            IsEqualGUID(&config.guidConfigBitstreamEncryption, &no_encrypt));
    EXPECT(ID3D11VideoDevice_CreateVideoDecoder(video, &desc, &config, &decoder), S_OK);
    REQUIRE(decoder);
    EXPECT(ID3D11VideoDecoder_GetCreationParameters(decoder, &got, &actual), S_OK);
    REQUIRE(!memcmp(&got, &desc, sizeof got) && !memcmp(&actual, &config, sizeof actual));
    EXPECT(ID3D11VideoDevice_CreateVideoDecoderOutputView(video, resource, &output, &view), S_OK);
    REQUIRE(view);
    REQUIRE(!submit_trial(context, decoder, view, VALID_IDR));
    REQUIRE(!submit_trial(context, decoder, view, BAD_MATRIX));
    REQUIRE(!submit_trial(context, decoder, view, BAD_DESCRIPTOR));
    REQUIRE(!submit_trial(context, decoder, view, VALID_IDR));
    REQUIRE(ID3D11VideoDevice_GetVideoDecoderProfileCount(video) == 0);
    result = 0;
done:
    if (view) ID3D11VideoDecoderOutputView_Release(view);
    if (decoder) ID3D11VideoDecoder_Release(decoder);
    if (context) ID3D11VideoContext_Release(context);
    if (immediate) ID3D11DeviceContext_Release(immediate);
    return result;
}
