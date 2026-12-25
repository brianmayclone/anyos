// What the decoders and the encoders share.
#pragma once
#include "video.h"
#include <libavutil/pixfmt.h>
#include <libswscale/swscale.h>

#define F(a, b, c, d) ((uint32_t)(a) << 24 | (uint32_t)(b) << 16 | (uint32_t)(c) << 8 | (uint32_t)(d))

/// The format of FFmpeg for one of Core Video, AV_PIX_FMT_NONE if there is none. `full` tells whether all values from 0 are used.
enum AVPixelFormat mxe_video_format(uint32_t name, int *full);
/// Threads for one film.
int mxe_video_threads(void);

uint64_t mxe_video_decoder(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);
uint64_t mxe_video_encoder(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);
