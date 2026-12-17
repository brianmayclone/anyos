// SPDX-License-Identifier: MIT
// Synchronous local NVENC adapter. Link against a native NVIDIA driver.
// No library loading, device passthrough or calls to an external process.
#include "../../../libs/libvideo_encoder/provider.h"
#include <ffnvcodec/dynlink_cuda.h>
#include <ffnvcodec/nvEncodeAPI.h>
#include <stdlib.h>
#include <string.h>

extern tcuInit cuInit;
extern tcuDeviceGet cuDeviceGet;
extern tcuCtxCreate_v2 cuCtxCreate_v2;
extern tcuCtxPopCurrent_v2 cuCtxPopCurrent_v2;
extern tcuCtxDestroy_v2 cuCtxDestroy_v2;

typedef struct {
    NV_ENCODE_API_FUNCTION_LIST api;
    CUcontext context;
    void *encoder;
    NV_ENC_INPUT_PTR input;
    NV_ENC_OUTPUT_PTR output;
    uint32_t width, height, index;
    int initialized;
} Avc;

static void close_session(void *ptr) {
    Avc *s = ptr;
    if (!s) return;
    if (s->encoder) {
        if (s->initialized) {
            NV_ENC_PIC_PARAMS eos = {.version = NV_ENC_PIC_PARAMS_VER, .encodePicFlags = NV_ENC_PIC_FLAG_EOS};
            s->api.nvEncEncodePicture(s->encoder, &eos);
        }
        if (s->output) s->api.nvEncDestroyBitstreamBuffer(s->encoder, s->output);
        if (s->input) s->api.nvEncDestroyInputBuffer(s->encoder, s->input);
        s->api.nvEncDestroyEncoder(s->encoder);
    }
    if (s->context) cuCtxDestroy_v2(s->context);
    free(s);
}

static int limit(Avc *s, NV_ENC_CAPS cap) {
    NV_ENC_CAPS_PARAM query = {.version = NV_ENC_CAPS_PARAM_VER, .capsToQuery = cap};
    int value = 0;
    if (s->api.nvEncGetEncodeCaps(s->encoder, NV_ENC_CODEC_H264_GUID, &query, &value) != NV_ENC_SUCCESS) return 0;
    return value;
}

static Avc *session(void) {
    CUdevice device;
    CUcontext previous;
    if (cuInit(0) || cuDeviceGet(&device, 0)) return NULL;
    Avc *s = calloc(1, sizeof(*s));
    if (!s) return NULL;
    s->api.version = NV_ENCODE_API_FUNCTION_LIST_VER;
    if (NvEncodeAPICreateInstance(&s->api) != NV_ENC_SUCCESS ||
        cuCtxCreate_v2(&s->context, CU_CTX_SCHED_BLOCKING_SYNC, device) ||
        cuCtxPopCurrent_v2(&previous)) goto fail;

    NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS open = {
        .version = NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER, .device = s->context,
        .deviceType = NV_ENC_DEVICE_TYPE_CUDA, .apiVersion = NVENCAPI_VERSION,
    };
    if (s->api.nvEncOpenEncodeSessionEx(&open, &s->encoder) != NV_ENC_SUCCESS) goto fail;

    // Request input formats for this codec, independent of GPU model names.
    NV_ENC_BUFFER_FORMAT formats[64];
    uint32_t count = 0;
    if (s->api.nvEncGetInputFormats(s->encoder, NV_ENC_CODEC_H264_GUID, formats,
                                  64, &count) != NV_ENC_SUCCESS || count > 64) goto fail;
    for (uint32_t i = 0; i < count; ++i)
        if (formats[i] == NV_ENC_BUFFER_FORMAT_ARGB) return s;
fail:
    close_session(s);
    return NULL;
}

static int32_t query(AnyVideoCaps *caps) {
    if (!caps) return -1;
    *caps = (AnyVideoCaps){0};
    Avc *s = session();
    if (!s) return -1;
    int w = limit(s, NV_ENC_CAPS_WIDTH_MAX);
    int h = limit(s, NV_ENC_CAPS_HEIGHT_MAX);
    close_session(s);
    if (w <= 0 || h <= 0) return -1;
    *caps = (AnyVideoCaps){ANYOS_VIDEO_AVC420_ANNEX_B | ANYOS_VIDEO_XRGB8888 | ANYOS_VIDEO_HARDWARE,
                           (uint32_t)w, (uint32_t)h};
    return 0;
}

static void *open_session(uint32_t w, uint32_t h, uint32_t qp) {
    if (qp > 51 || !w || !h || (w | h) % 16 || w > 4096 || h > 4096) return NULL;
    Avc *s = session();
    if (!s) return NULL;
    s->width = w;
    s->height = h;
    NV_ENC_PRESET_CONFIG preset = {.version = NV_ENC_PRESET_CONFIG_VER};
    preset.presetCfg.version = NV_ENC_CONFIG_VER;
    if (s->api.nvEncGetEncodePresetConfigEx(s->encoder, NV_ENC_CODEC_H264_GUID,
            NV_ENC_PRESET_P2_GUID, NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY, &preset) != NV_ENC_SUCCESS) goto fail;
    NV_ENC_CONFIG *cfg = &preset.presetCfg;
    cfg->profileGUID = NV_ENC_H264_PROFILE_MAIN_GUID;
    cfg->frameIntervalP = 1;
    cfg->gopLength = NVENC_INFINITE_GOPLENGTH;
    cfg->rcParams.rateControlMode = NV_ENC_PARAMS_RC_CONSTQP;
    cfg->rcParams.constQP = (NV_ENC_QP){qp, qp, qp};
    cfg->rcParams.enableLookahead = 0;
    cfg->rcParams.lookaheadDepth = 0;
    cfg->rcParams.zeroReorderDelay = 1;
    cfg->encodeCodecConfig.h264Config.chromaFormatIDC = 1;
    cfg->encodeCodecConfig.h264Config.repeatSPSPPS = 1;
    cfg->encodeCodecConfig.h264Config.idrPeriod = NVENC_INFINITE_GOPLENGTH;
    NV_ENC_CONFIG_H264_VUI_PARAMETERS *vui = &cfg->encodeCodecConfig.h264Config.h264VUIParameters;
    vui->videoSignalTypePresentFlag = 1;
    vui->videoFormat = 5;
    vui->videoFullRangeFlag = 1;
    vui->colourDescriptionPresentFlag = 1;
    vui->colourPrimaries = NV_ENC_VUI_COLOR_PRIMARIES_BT709;
    vui->transferCharacteristics = NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
    vui->colourMatrix = NV_ENC_VUI_MATRIX_COEFFS_BT709;
    NV_ENC_INITIALIZE_PARAMS init = {
        .version = NV_ENC_INITIALIZE_PARAMS_VER, .encodeGUID = NV_ENC_CODEC_H264_GUID,
        .presetGUID = NV_ENC_PRESET_P2_GUID, .tuningInfo = NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY,
        .encodeWidth = w, .encodeHeight = h, .darWidth = w, .darHeight = h,
        .frameRateNum = 60, .frameRateDen = 1, .enablePTD = 1, .encodeConfig = cfg,
    };
    if (s->api.nvEncInitializeEncoder(s->encoder, &init) != NV_ENC_SUCCESS) goto fail;
    s->initialized = 1;
    NV_ENC_CREATE_INPUT_BUFFER input = {
        .version = NV_ENC_CREATE_INPUT_BUFFER_VER, .width = w, .height = h,
        .bufferFmt = NV_ENC_BUFFER_FORMAT_ARGB,
    };
    if (s->api.nvEncCreateInputBuffer(s->encoder, &input) != NV_ENC_SUCCESS) goto fail;
    s->input = input.inputBuffer;
    NV_ENC_CREATE_BITSTREAM_BUFFER output = {.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER};
    if (s->api.nvEncCreateBitstreamBuffer(s->encoder, &output) != NV_ENC_SUCCESS) goto fail;
    s->output = output.bitstreamBuffer;
    return s;
fail:
    close_session(s);
    return NULL;
}

static int32_t encode(void *ptr, const uint32_t *rgb, uint32_t width, uint32_t height,
                      size_t stride, uint32_t force_idr, uint8_t *dst, size_t capacity,
                      size_t *written) {
    Avc *s = ptr;
    if (!s || !rgb || !dst || !written || !width || !height || stride < width ||
        width > s->width || height > s->height || stride > SIZE_MAX / height / 4) return -1;
    *written = 0;
    NV_ENC_LOCK_INPUT_BUFFER lock = {.version = NV_ENC_LOCK_INPUT_BUFFER_VER, .inputBuffer = s->input};
    if (s->api.nvEncLockInputBuffer(s->encoder, &lock) != NV_ENC_SUCCESS) return -1;
    int valid = lock.bufferDataPtr && lock.pitch >= s->width * 4 && lock.pitch % 4 == 0;
    if (valid) {
        for (size_t y = 0; y < s->height; ++y) {
            const uint32_t *src = rgb + (y < height ? y : height - 1) * stride;
            uint32_t *line = (uint32_t *)((uint8_t *)lock.bufferDataPtr + y * lock.pitch);
            memcpy(line, src, width * sizeof(*src));
            for (size_t x = width; x < s->width; ++x) line[x] = src[width-1];
        }
    }
    if (s->api.nvEncUnlockInputBuffer(s->encoder, s->input) != NV_ENC_SUCCESS || !valid) return -1;
    NV_ENC_PIC_PARAMS pic = {
        .version = NV_ENC_PIC_PARAMS_VER, .inputBuffer = s->input, .outputBitstream = s->output,
        .bufferFmt = NV_ENC_BUFFER_FORMAT_ARGB, .inputWidth = s->width, .inputHeight = s->height,
        .inputPitch = lock.pitch, .pictureStruct = NV_ENC_PIC_STRUCT_FRAME, .frameIdx = s->index++,
        .encodePicFlags = force_idr ? NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS : 0,
    };
    if (s->api.nvEncEncodePicture(s->encoder, &pic) != NV_ENC_SUCCESS) return -1;
    NV_ENC_LOCK_BITSTREAM result = {.version = NV_ENC_LOCK_BITSTREAM_VER, .outputBitstream = s->output};
    if (s->api.nvEncLockBitstream(s->encoder, &result) != NV_ENC_SUCCESS) return -1;
    if (result.bitstreamBufferPtr && result.bitstreamSizeInBytes <= capacity) {
        memcpy(dst, result.bitstreamBufferPtr, result.bitstreamSizeInBytes);
        *written = result.bitstreamSizeInBytes;
    }
    if (s->api.nvEncUnlockBitstream(s->encoder, s->output) != NV_ENC_SUCCESS) return -1;
    return *written ? 0 : -1;
}

const AnyVideoEncoder anyos_nvenc = {
    ANYOS_VIDEO_PROVIDER_VERSION, sizeof(AnyVideoEncoder),
    query, open_session, encode, close_session
};
