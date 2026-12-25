#include "video.h"
#include <libavcodec/avcodec.h>
#include <libavutil/cpu.h>
#include <libavutil/pixdesc.h>
#include <libswscale/swscale.h>
#include <stdlib.h>
#include <string.h>

typedef struct Decoder {
  AVCodecContext *context;
  AVFrame *frame;
  AVPacket *packet;
  struct SwsContext *scale;
} Decoder;

#define F(a, b, c, d) ((uint32_t)(a) << 24 | (uint32_t)(b) << 16 | (uint32_t)(c) << 8 | (uint32_t)(d))

static enum AVCodecID codec(uint32_t name) {
  switch (name) {
    case F('a', 'v', 'c', '1'): case F('a', 'v', 'c', '3'): return AV_CODEC_ID_H264;
    case F('h', 'v', 'c', '1'): case F('h', 'e', 'v', '1'): return AV_CODEC_ID_HEVC;
    case F('a', 'p', 'c', 'o'): case F('a', 'p', 'c', 's'): case F('a', 'p', 'c', 'n'): case F('a', 'p', 'c', 'h'):
    case F('a', 'p', '4', 'h'): case F('a', 'p', '4', 'x'): return AV_CODEC_ID_PRORES;
    case F('j', 'p', 'e', 'g'): case F('d', 'm', 'b', '1'): return AV_CODEC_ID_MJPEG;
    case F('m', 'p', '2', 'v'): return AV_CODEC_ID_MPEG2VIDEO;
    case F('m', 'p', '4', 'v'): return AV_CODEC_ID_MPEG4;
  }
  return AV_CODEC_ID_NONE;
}

static void stop(Decoder *d) {
  avcodec_free_context(&d->context);
  av_frame_free(&d->frame);
  av_packet_free(&d->packet);
  sws_freeContext(d->scale);
  free(d);
}

static Decoder *start(const MXEVideoFormat *f) {
  av_log_set_level(AV_LOG_QUIET);
  const AVCodec *k = avcodec_find_decoder(codec(f->codec));
  Decoder *d = k ? calloc(1, sizeof *d) : NULL;
  if (!d) return NULL;
  d->context = avcodec_alloc_context3(k);
  d->frame = av_frame_alloc();
  d->packet = av_packet_alloc();
  AVCodecContext *c = d->context;
  if (!c || !d->frame || !d->packet) { stop(d); return NULL; }
  c->width = f->width;
  c->height = f->height;
  c->codec_tag = __builtin_bswap32(f->codec);
  // Pictures of one packet come out before the next goes in, so only the parts of a picture are shared.
  c->flags |= AV_CODEC_FLAG_LOW_DELAY | AV_CODEC_FLAG_OUTPUT_CORRUPT;
  c->thread_type = FF_THREAD_SLICE;
  int most = av_cpu_count();
  c->thread_count = f->threads ? (int)f->threads : most > 8 ? 8 : most;
  if (f->setup && f->bytes && f->bytes < 1 << 20) {
    c->extradata = av_mallocz(f->bytes + AV_INPUT_BUFFER_PADDING_SIZE);
    if (!c->extradata) { stop(d); return NULL; }
    memcpy(c->extradata, f->setup, f->bytes);
    c->extradata_size = (int)f->bytes;
  }
  if (avcodec_open2(c, k, NULL) < 0) { stop(d); return NULL; }
  return d;
}

static uint64_t decode(Decoder *d, const uint8_t *bytes, uint64_t length, MXEVideoPicture *out) {
  if (!length || length > 1 << 30 || av_new_packet(d->packet, (int)length) < 0) return 2;
  memcpy(d->packet->data, bytes, length);
  int error = avcodec_send_packet(d->context, d->packet);
  av_packet_unref(d->packet);
  if (error < 0) return 2;
  error = avcodec_receive_frame(d->context, d->frame);
  if (error == AVERROR(EAGAIN)) return 0;
  if (error < 0) return 2;
  const AVFrame *f = d->frame;
  const AVPixFmtDescriptor *p = av_pix_fmt_desc_get(f->format);
  if (!p) return 2;
  *out = (MXEVideoPicture){f->width, f->height, (uint32_t)p->comp[0].depth, 1u << p->log2_chroma_w, 1u << p->log2_chroma_h,
                           f->color_range == AVCOL_RANGE_JPEG || f->format == AV_PIX_FMT_YUVJ420P || f->format == AV_PIX_FMT_YUVJ422P || f->format == AV_PIX_FMT_YUVJ444P,
                           (p->flags & AV_PIX_FMT_FLAG_ALPHA) != 0, (f->flags & AV_FRAME_FLAG_KEY) != 0, f->color_primaries, f->color_trc, f->colorspace};
  return 1;
}

// The format of Core Video, that of FFmpeg, and whether all values from 0 are used.
static const struct { uint32_t name; enum AVPixelFormat format; int full; } formats[] = {
  {F('4', '2', '0', 'v'), AV_PIX_FMT_NV12, 0}, {F('4', '2', '0', 'f'), AV_PIX_FMT_NV12, 1}, {F('4', '2', '2', 'v'), AV_PIX_FMT_NV16, 0}, {F('4', '2', '2', 'f'), AV_PIX_FMT_NV16, 1},
  {F('4', '4', '4', 'v'), AV_PIX_FMT_NV24, 0}, {F('4', '4', '4', 'f'), AV_PIX_FMT_NV24, 1}, {F('x', '4', '2', '0'), AV_PIX_FMT_P010LE, 0}, {F('x', 'f', '2', '0'), AV_PIX_FMT_P010LE, 1},
  {F('x', '4', '2', '2'), AV_PIX_FMT_P210LE, 0}, {F('x', 'f', '2', '2'), AV_PIX_FMT_P210LE, 1}, {F('x', '4', '4', '4'), AV_PIX_FMT_P410LE, 0}, {F('x', 'f', '4', '4'), AV_PIX_FMT_P410LE, 1},
  {F('s', 'v', '2', '2'), AV_PIX_FMT_P216LE, 0}, {F('s', 'v', '4', '4'), AV_PIX_FMT_P416LE, 0}, {F('y', '4', '2', '0'), AV_PIX_FMT_YUV420P, 0}, {F('f', '4', '2', '0'), AV_PIX_FMT_YUV420P, 1},
  {F('2', 'v', 'u', 'y'), AV_PIX_FMT_UYVY422, 0}, {F('y', 'u', 'v', 's'), AV_PIX_FMT_YUYV422, 0}, {F('y', 'u', 'v', 'f'), AV_PIX_FMT_YUYV422, 1},
  {F('B', 'G', 'R', 'A'), AV_PIX_FMT_BGRA, 1}, {32, AV_PIX_FMT_ARGB, 1}, {F('R', 'G', 'B', 'A'), AV_PIX_FMT_RGBA, 1}, {F('A', 'B', 'G', 'R'), AV_PIX_FMT_ABGR, 1},
};

static uint64_t copy(Decoder *d, const MXEVideoTarget *t) {
  const AVFrame *f = d->frame;
  size_t n = 0;
  while (n < sizeof formats / sizeof *formats && formats[n].name != t->format) n++;
  if (n == sizeof formats / sizeof *formats || !f->data[0]) return 0;
  int full = formats[n].full, from = f->color_range == AVCOL_RANGE_JPEG;
  d->scale = sws_getCachedContext(d->scale, f->width, f->height, f->format, t->width, t->height, formats[n].format,
                                  t->width == f->width && t->height == f->height ? SWS_POINT : SWS_BICUBIC, NULL, NULL, NULL);
  if (!d->scale) return 0;
  const int *k = sws_getCoefficients(f->colorspace == AVCOL_SPC_UNSPECIFIED ? (f->height > 576 ? SWS_CS_ITU709 : SWS_CS_ITU601) : f->colorspace);
  sws_setColorspaceDetails(d->scale, k, from, k, full, 0, 1 << 16, 1 << 16);
  uint8_t *to[4];
  int rows[4];
  for (int i = 0; i < 4; i++) { to[i] = t->plane[i]; rows[i] = (int)t->row[i]; }
  return sws_scale(d->scale, (const uint8_t *const *)f->data, f->linesize, 0, f->height, to, rows) > 0;
}

static enum AVPixelFormat known(uint32_t name, int *full) {
  for (size_t n = 0; n < sizeof formats / sizeof *formats; n++) if (formats[n].name == name) { *full = formats[n].full; return formats[n].format; }
  return AV_PIX_FMT_NONE;
}

static uint64_t convert(const MXEVideoTarget *from, const MXEVideoTarget *to, uint64_t matrix, uint64_t other) {
  int full = 0, wanted = 0;
  enum AVPixelFormat a = known(from->format, &full), b = known(to->format, &wanted);
  if (a == AV_PIX_FMT_NONE || b == AV_PIX_FMT_NONE) return 0;
  struct SwsContext *s = sws_getContext(from->width, from->height, a, to->width, to->height, b,
                                        from->width == to->width && from->height == to->height ? SWS_POINT : SWS_BICUBIC, NULL, NULL, NULL);
  if (!s) return 0;
  sws_setColorspaceDetails(s, sws_getCoefficients((int)matrix), full, sws_getCoefficients((int)other), wanted, 0, 1 << 16, 1 << 16);
  int in[4], out[4];
  for (int i = 0; i < 4; i++) { in[i] = (int)from->row[i]; out[i] = (int)to->row[i]; }
  int done = sws_scale(s, (const uint8_t *const *)from->plane, in, 0, from->height, to->plane, out);
  sws_freeContext(s);
  return done > 0;
}

uint64_t mxe_video(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
  switch (call) {
    case MXE_VIDEO_KNOWS: return codec((uint32_t)a) != AV_CODEC_ID_NONE;
    case MXE_VIDEO_OPEN: return (uint64_t)start((const MXEVideoFormat *)a);
    case MXE_VIDEO_DECODE: return decode((Decoder *)a, (const uint8_t *)b, c, (MXEVideoPicture *)d);
    case MXE_VIDEO_COPY: return copy((Decoder *)a, (const MXEVideoTarget *)b);
    case MXE_VIDEO_CONVERT: return convert((const MXEVideoTarget *)a, (const MXEVideoTarget *)b, c, d);
    case MXE_VIDEO_CLOSE: if (a) stop((Decoder *)a); return 1;
  }
  return 0;
}
