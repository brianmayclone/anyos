/* SPDX-License-Identifier: MIT
 * Single-stream VM fixture for the optional video provider. No decoder.
 * The guest selects a mode between closed streams and checks call counts.
 */
#include "../../../libs/libvideo/codec.h"

#define EXPORT __attribute__((visibility("default")))
enum { WIDTH = 320, HEIGHT = 240, PIXELS = WIDTH * HEIGHT };
static int mode;
static unsigned counts, frame;

EXPORT void model_mode(int selected) {
    mode = selected;
    counts = frame = 0;
}

EXPORT unsigned model_counts(void) {
    return counts;
}

static void *model_open(const VideoSource *source, VideoInfo *out) {
    counts++;
    if (!source || !source->read_at || !out) return 0;
    /* Move the shared file cursor even when declining the stream. */
    uint8_t sample[8];
    if (source->read_at(source->user, 16, sample, sizeof(sample)) != (int)sizeof(sample))
        return 0;
    if (mode == 0) return 0;
    out->width = mode == 1 ? WIDTH + 1 : WIDTH;
    out->height = HEIGHT;
    out->fps_milli = mode == 8 ? 60000 : 25000;
    out->reserved = 0;
    out->duration_ms = mode == 8 ? 5000 : 1000;
    frame = 0;
    return &frame;
}

static int model_next(void *ctx, uint32_t *pixels, uint64_t capacity, uint64_t *pts_ms) {
    counts += 100;
    if (ctx != &frame || !pixels || !pts_ms || capacity < PIXELS) return -1;
    if (mode == 5 && frame == 2) return 0;
    if (mode == 2 || mode == 6 || frame == (mode == 8 ? 280u : 2u)) {
        /* Neither the partial image nor its timestamp should escape fallback. */
        pixels[0] = 0xffbadbad;
        pixels[PIXELS - 1] = 0xffbadbad;
        *pts_ms = 999;
        return -1;
    }
    for (unsigned i = 0; i < PIXELS; ++i) pixels[i] = 0xff123456;
    *pts_ms = mode == 8 ? (frame * 1000 + 30) / 60 : 40 * frame;
    ++frame;
    if (mode == 7) *pts_ms += 1; /* No such timestamp in the real clip. */
    return 1;
}

static int model_seek(void *ctx, uint64_t ms) {
    counts += 1000000;
    if (ctx != &frame || mode == 4) return 0;
    frame = ms >= 40 ? 1 : 0;
    return 1;
}

static void model_close(void *ctx) {
    (void)ctx;
    counts += 10000;
}

EXPORT const VideoApi *anyos_video_gpu_api(void) {
    static const VideoApi api = {
        1, sizeof(VideoApi), model_open, model_next, model_seek, model_close, 0, 0
    };
    return &api;
}
