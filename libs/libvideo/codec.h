/* SPDX-License-Identifier: MIT
 * anyOS video provider v1. All functions use the x86-64 C ABI. Decoders
 * borrow the file until close. Returned frames are 0xFFRRGGBB in display
 * order. A successful seek returns to a keyframe at or before the target.
 */
#include <stdint.h>
typedef struct {
    uint32_t width, height, fps_milli, reserved;
    uint64_t duration_ms;
} VideoInfo;
/* The provider copies this descriptor, then calls read_at synchronously.
 * Return bytes read, zero for EOF and a negative value for a read error.
 * Length zero selects a source with unknown final length. Its immutable
 * prefix supports indexed rewind within bytes already read.
 * For these sources -2 indicates a temporary boundary before another append. */
typedef struct {
    void *user;
    uint64_t length;
    int (*read_at)(void *user, uint64_t offset, uint8_t *dst, int capacity);
} VideoSource;
typedef struct {
    uint32_t version, size;
    void *(*open)(const VideoSource *source, VideoInfo *out);
    /* 1 frame, 0 end of stream, negative on failure. */
    int (*next)(void *, uint32_t *pixels, uint64_t capacity, uint64_t *pts_ms);
    int (*seek)(void *, uint64_t ms);
    void (*close)(void *);
    /* Optional trailing entries. Check size before use. Audio contexts use
     * independent sources, the same seek/close functions and the container
     * time base. Output is interleaved stereo S16 at 48 kHz. */
    void *(*open_audio)(const VideoSource *source);
    /* Return stereo frames written, zero at EOF or negative on failure. */
    int (*next_pcm)(void *, int16_t *samples, int frames, uint64_t *pts_ms);
} VideoApi;
const VideoApi *anyos_video_api(void);
/* Optional query. Its absence means AV1 is unavailable. */
int anyos_video_supports_av1(void);

/* Optional /Libraries/Codecs/video_gpu.so, video only. Use the same v1
 * prefix through close. Each handle is independent and may be used alongside
 * other handles without a global lock. Only accept complete seekable sources
 * with the same metadata, keyframe seeks and strictly increasing display PTS
 * as the regular provider. Decline unsupported streams at open. Return a
 * negative next status on failure (including device loss), never EOF. No
 * asynchronous access to source or output memory after a call returns.
 * The provider owns device recovery and safe retirement of outstanding work. */
const VideoApi *anyos_video_gpu_api(void);
