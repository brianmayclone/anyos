// SPDX-License-Identifier: MIT
// C mirror of libs/libgpu_abi/src/video.rs. Local trusted providers only.
#ifndef ANYOS_VIDEO_ENCODER_PROVIDER_H
#define ANYOS_VIDEO_ENCODER_PROVIDER_H

#include <stddef.h>
#include <stdint.h>

enum {
    ANYOS_VIDEO_PROVIDER_VERSION = 1,
    ANYOS_VIDEO_AVC420_ANNEX_B = 1,
    ANYOS_VIDEO_XRGB8888 = 2,
    ANYOS_VIDEO_HARDWARE = 4,
};

typedef struct {
    uint32_t flags, max_width, max_height;
} AnyVideoCaps;

typedef struct {
    uint32_t version, size;
    int32_t (*query)(AnyVideoCaps *caps);
    void *(*open)(uint32_t coded_width, uint32_t coded_height, uint32_t qp);
    int32_t (*encode)(void *context, const uint32_t *xrgb,
                      uint32_t width, uint32_t height, size_t stride_pixels,
                      uint32_t force_idr, uint8_t *dst, size_t capacity, size_t *written);
    void (*close)(void *context);
} AnyVideoEncoder;

#endif
