// SPDX-License-Identifier: MIT
#include "codec.h"
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/cpu.h>
#include <libswscale/swscale.h>

#define MAX_PIXELS (4096 * 2304)
typedef struct {
    VideoSource source;
    int64_t size, offset, origin, frame_ms, next_ms;
    AVIOContext *io;
    AVFormatContext *format;
    AVCodecContext *decoder;
    AVFrame *frame;
    AVPacket *packet;
    struct SwsContext *scale;
    int stream, width, height, draining;
} Movie;

static int read_bytes(void *opaque, uint8_t *dst, int n) {
    Movie *m = opaque;
    if (m->offset == m->size) return AVERROR_EOF;
    if (n <= 0) return AVERROR(EINVAL);
    if (n > m->size - m->offset) n = m->size - m->offset;
    int got = m->source.read_at(m->source.user, m->offset, dst, n);
    if (got <= 0 || got > n) return AVERROR(EIO);
    m->offset += got;
    return got;
}

static int64_t seek_bytes(void *opaque, int64_t pos, int whence) {
    Movie *m = opaque;
    whence &= ~AVSEEK_FORCE;
    if (whence == AVSEEK_SIZE) return m->size;
    int64_t base;
    switch (whence) {
    case SEEK_SET: base = 0; break;
    case SEEK_CUR: base = m->offset; break;
    case SEEK_END: base = m->size; break;
    default: return AVERROR(EINVAL);
    }
    if (pos < -base || pos > m->size - base) return AVERROR(EINVAL);
    return m->offset = base + pos;
}

static void movie_close(void *ctx) {
    Movie *m = ctx;
    if (!m) return;
    sws_freeContext(m->scale);
    av_frame_free(&m->frame);
    av_packet_free(&m->packet);
    avcodec_free_context(&m->decoder);
    avformat_close_input(&m->format);
    if (m->io) av_freep(&m->io->buffer);
    avio_context_free(&m->io);
    av_free(m);
}

static const AVRational ms = {1, 1000};

static void *movie_open(const VideoSource *source, VideoInfo *out) {
    if (!source || !source->read_at || source->length < 4 ||
        source->length > INT64_MAX || !out) return NULL;
    av_log_set_level(AV_LOG_QUIET);
    // Keep SIMD within the context saved by the x86-64 guest.
    av_force_cpu_flags(av_get_cpu_flags() & (AV_CPU_FLAG_MMX | AV_CPU_FLAG_MMXEXT |
        AV_CPU_FLAG_SSE | AV_CPU_FLAG_SSE2 | AV_CPU_FLAG_SSE3 | AV_CPU_FLAG_SSSE3 |
        AV_CPU_FLAG_SSE4 | AV_CPU_FLAG_SSE42));
    Movie *m = av_mallocz(sizeof(*m));
    if (!m) return NULL;
    m->size = source->length;
    m->source = *source;
    m->format = avformat_alloc_context();
    m->frame = av_frame_alloc();
    m->packet = av_packet_alloc();
    if (!m->format || !m->frame || !m->packet) goto fail;
    unsigned char *buf = av_malloc(131072);
    if (!buf) goto fail;
    m->io = avio_alloc_context(buf, 131072, 0, m, read_bytes, NULL, seek_bytes);
    if (!m->io) { av_free(buf); goto fail; }
    m->format->pb = m->io;
    m->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    m->format->max_streams = 64;
    m->format->max_analyze_duration = 2000000;
    m->format->probesize = 2 * 1024 * 1024;
    if (avformat_open_input(&m->format, NULL, NULL, NULL) < 0 ||
        avformat_find_stream_info(m->format, NULL) < 0) goto fail;
    const AVCodec *codec = NULL;
    m->stream = av_find_best_stream(m->format, AVMEDIA_TYPE_VIDEO, -1, -1, &codec, 0);
    if (m->stream < 0) goto fail;
    AVStream *s = m->format->streams[m->stream];
    m->decoder = avcodec_alloc_context3(codec);
    if (!m->decoder || avcodec_parameters_to_context(m->decoder, s->codecpar) < 0) goto fail;
    m->decoder->max_pixels = MAX_PIXELS;
    m->decoder->thread_count = 1;
    m->decoder->pkt_timebase = s->time_base;
    if (avcodec_open2(m->decoder, codec, NULL) < 0) goto fail;
    m->width = m->decoder->width;
    m->height = m->decoder->height;
    if (m->width <= 0 || m->height <= 0 || (int64_t)m->width * m->height > MAX_PIXELS) goto fail;
    AVRational rate = av_guess_frame_rate(m->format, s, NULL);
    int64_t fps = rate.num > 0 && rate.den > 0 ? av_rescale(rate.num, 1000, rate.den) : 0;
    if (fps < 1 || fps > 240000) fps = 25000;
    m->frame_ms = av_rescale(1, 1000000, fps);
    int64_t duration = s->duration > 0 ? av_rescale_q(s->duration, s->time_base, ms) :
        m->format->duration > 0 ? m->format->duration / 1000 : 0;
    m->origin = s->start_time;
    *out = (VideoInfo){m->width, m->height, fps, 0, duration > 0 ? duration : 0};
    return m;
fail:
    movie_close(m);
    return NULL;
}

static int movie_next(void *ctx, uint32_t *pixels, uint64_t capacity, uint64_t *pts_ms) {
    Movie *m = ctx;
    if (!m || !pixels || !pts_ms || capacity < (uint64_t)m->width * m->height) return -1;
    AVFrame *f = m->frame;
    for (;;) {
        int result = avcodec_receive_frame(m->decoder, f);
        if (!result) break;
        if (result == AVERROR_EOF) return 0;
        if (result != AVERROR(EAGAIN) || m->draining) return -1;
        do {
            av_packet_unref(m->packet);
            result = av_read_frame(m->format, m->packet);
        } while (result == 0 && m->packet->stream_index != m->stream);
        if (result < 0 && result != AVERROR_EOF) return -1;
        m->draining = result == AVERROR_EOF;
        result = avcodec_send_packet(m->decoder, m->draining ? NULL : m->packet);
        av_packet_unref(m->packet);
        if (result < 0) return -1;
    }
    if (f->width != m->width || f->height != m->height) return -1;
    m->scale = sws_getCachedContext(m->scale, f->width, f->height, f->format,
        m->width, m->height, AV_PIX_FMT_BGRA, SWS_BILINEAR, NULL, NULL, NULL);
    if (!m->scale) return -1;
    uint8_t *planes[4] = {(uint8_t *)pixels};
    int stride[4] = {m->width * 4};
    if (sws_scale(m->scale, (const uint8_t *const *)f->data, f->linesize, 0, f->height,
                  planes, stride) != m->height) return -1;
    int64_t timestamp = f->best_effort_timestamp;
    int64_t time = m->next_ms;
    if (timestamp != AV_NOPTS_VALUE) {
        if (m->origin == AV_NOPTS_VALUE) m->origin = timestamp;
        int64_t delta = av_sat_sub64(timestamp, m->origin);
        time = av_rescale_q(delta, m->format->streams[m->stream]->time_base, ms);
    }
    if (time < 0) time = 0;
    *pts_ms = time;
    m->next_ms = av_sat_add64(time, m->frame_ms);
    av_frame_unref(f);
    return 1;
}

static int movie_seek(void *ctx, uint64_t time) {
    Movie *m = ctx;
    if (!m || time > INT64_MAX) return 0;
    AVStream *s = m->format->streams[m->stream];
    int64_t ts = av_rescale_q(time, ms, s->time_base);
    if (m->origin != AV_NOPTS_VALUE) ts = av_sat_add64(ts, m->origin);
    if (av_seek_frame(m->format, m->stream, ts, AVSEEK_FLAG_BACKWARD) < 0) return 0;
    avcodec_flush_buffers(m->decoder);
    av_frame_unref(m->frame);
    m->draining = 0;
    m->next_ms = time;
    return 1;
}

const VideoApi *anyos_video_api(void) {
    static const VideoApi api = {1, sizeof(VideoApi), movie_open, movie_next, movie_seek, movie_close};
    return &api;
}
