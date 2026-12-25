// Decoders for films, and pictures of one format in another.
#include "formats.h"
#include <libavcodec/avcodec.h>
#include <libavutil/pixdesc.h>
#include <stdlib.h>
#include <string.h>

typedef struct Decoder {
  AVCodecContext *context;
  AVFrame *frame;
  AVPacket *packet;
  struct SwsContext *scale;
} Decoder;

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
  c->thread_count = f->threads ? (int)f->threads : mxe_video_threads();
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

static uint64_t copy(Decoder *d, const MXEVideoTarget *t) {
  const AVFrame *f = d->frame;
  int full = 0;
  enum AVPixelFormat wanted = mxe_video_format(t->format, &full);
  if (wanted == AV_PIX_FMT_NONE || !f->data[0]) return 0;
  int from = f->color_range == AVCOL_RANGE_JPEG;
  d->scale = sws_getCachedContext(d->scale, f->width, f->height, f->format, t->width, t->height, wanted,
                                  t->width == f->width && t->height == f->height ? SWS_POINT : SWS_BICUBIC, NULL, NULL, NULL);
  if (!d->scale) return 0;
  const int *k = sws_getCoefficients(f->colorspace == AVCOL_SPC_UNSPECIFIED ? (f->height > 576 ? SWS_CS_ITU709 : SWS_CS_ITU601) : f->colorspace);
  sws_setColorspaceDetails(d->scale, k, from, k, full, 0, 1 << 16, 1 << 16);
  uint8_t *to[4];
  int rows[4];
  for (int i = 0; i < 4; i++) { to[i] = t->plane[i]; rows[i] = (int)t->row[i]; }
  return sws_scale(d->scale, (const uint8_t *const *)f->data, f->linesize, 0, f->height, to, rows) > 0;
}

static uint64_t convert(const MXEVideoTarget *from, const MXEVideoTarget *to, uint64_t matrix, uint64_t other) {
  int full = 0, wanted = 0;
  enum AVPixelFormat a = mxe_video_format(from->format, &full), b = mxe_video_format(to->format, &wanted);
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

uint64_t mxe_video_decoder(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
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
