// Encoders for films: H.264 with OpenH264, ProRes with FFmpeg.
#include "formats.h"
#include <libavcodec/avcodec.h>
#include <libavutil/opt.h>
#include <stdlib.h>
#include <string.h>

typedef struct Encoder {
  AVCodecContext *context;
  AVFrame *frame;
  AVPacket *packet;
  struct SwsContext *scale;
  uint8_t *bytes;  // of H.264, each part after its length
  int64_t count;
  int matrix;
} Encoder;

/// The number of a kind of ProRes for prores_ks, -1 if it is none.
static int prores(uint32_t name) {
  static const uint32_t all[] = {F('a', 'p', 'c', 'o'), F('a', 'p', 'c', 's'), F('a', 'p', 'c', 'n'), F('a', 'p', 'c', 'h'), F('a', 'p', '4', 'h'), F('a', 'p', '4', 'x')};
  for (int i = 0; i < 6; i++) if (all[i] == name) return i;
  return -1;
}

static const AVCodec *find(uint32_t name) {
  if (name == F('a', 'v', 'c', '1')) return avcodec_find_encoder_by_name("libopenh264");
  return prores(name) >= 0 ? avcodec_find_encoder_by_name("prores_ks") : NULL;
}

static void stop(Encoder *e) {
  avcodec_free_context(&e->context);
  av_frame_free(&e->frame);
  av_packet_free(&e->packet);
  sws_freeContext(e->scale);
  free(e->bytes);
  free(e);
}

/// Start codes between the parts of H.264 become lengths, as in the samples of a film.
static uint64_t measured(Encoder *e, const uint8_t *in, uint64_t length) {
  uint8_t *out = realloc(e->bytes, length * 2 + 16);
  if (!out) return 0;
  e->bytes = out;
  uint64_t used = 0, at = 0;
  while (at + 3 <= length && (in[at] || in[at + 1] || in[at + 2] != 1)) at++;
  while (at + 3 <= length) {
    uint64_t from = at += 3;
    while (at < length && !(at + 3 <= length && !in[at] && !in[at + 1] && in[at + 2] == 1)) at++;
    uint64_t end = at;
    while (end > from && !in[end - 1]) end--;
    uint32_t n = __builtin_bswap32((uint32_t)(end - from));
    memcpy(out + used, &n, 4);
    memcpy(out + used + 4, in + from, end - from);
    used += 4 + end - from;
  }
  return used;
}

static Encoder *begin(const MXEVideoEncoding *f, MXEVideoBytes *setup) {
  av_log_set_level(AV_LOG_QUIET);
  *setup = (MXEVideoBytes){0};
  const AVCodec *k = find(f->codec);
  if (!k || f->width <= 0 || f->height <= 0) return NULL;
  Encoder *e = calloc(1, sizeof *e);
  if (!e) return NULL;
  AVCodecContext *c = e->context = avcodec_alloc_context3(k);
  e->frame = av_frame_alloc();
  e->packet = av_packet_alloc();
  if (!c || !e->frame || !e->packet) { stop(e); return NULL; }
  int kind = prores(f->codec);
  uint32_t rate = f->rate ? f->rate : 25, scale = f->scale ? f->scale : 1;
  c->width = f->width;
  c->height = f->height;
  c->framerate = (AVRational){(int)rate, (int)scale};
  c->time_base = av_inv_q(c->framerate);
  c->color_range = AVCOL_RANGE_MPEG;
  c->color_primaries = f->primaries ? f->primaries : AVCOL_PRI_UNSPECIFIED;
  c->color_trc = f->transfer ? f->transfer : AVCOL_TRC_UNSPECIFIED;
  c->colorspace = f->matrix ? f->matrix : AVCOL_SPC_UNSPECIFIED;
  e->matrix = c->colorspace == AVCOL_SPC_UNSPECIFIED ? (f->height > 576 ? SWS_CS_ITU709 : SWS_CS_ITU601) : c->colorspace;
  c->thread_count = mxe_video_threads();
  AVDictionary *options = NULL;
  if (kind >= 0) {
    c->pix_fmt = kind >= 4 ? AV_PIX_FMT_YUVA444P10 : AV_PIX_FMT_YUV422P10;
    c->thread_type = FF_THREAD_SLICE;
    av_dict_set_int(&options, "profile", kind, 0);
    if (kind >= 4) av_dict_set(&options, "alpha_bits", "16", 0);
  } else {
    double pictures = (double)rate / scale, pixels = (double)f->width * f->height;
    c->pix_fmt = AV_PIX_FMT_YUV420P;
    c->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
    c->bit_rate = f->bits ? (int64_t)f->bits : (int64_t)(pixels * pictures * 0.15);
    c->rc_max_rate = c->bit_rate + c->bit_rate / 2;
    c->gop_size = f->distance ? (int)f->distance : (int)(pictures * 2 + 0.5);
    c->profile = f->profile == 66 ? AV_PROFILE_H264_CONSTRAINED_BASELINE : f->profile == 77 ? AV_PROFILE_H264_MAIN : AV_PROFILE_H264_HIGH;
    av_dict_set(&options, "rc_mode", "bitrate", 0);
  }
  int error = avcodec_open2(c, k, &options);
  av_dict_free(&options);
  e->frame->format = c->pix_fmt;
  e->frame->width = c->width;
  e->frame->height = c->height;
  // ProRes writes down the colours of the picture, not those of the encoder.
  e->frame->color_range = c->color_range;
  e->frame->color_primaries = c->color_primaries;
  e->frame->color_trc = c->color_trc;
  e->frame->colorspace = c->colorspace;
  if (error < 0 || av_frame_get_buffer(e->frame, 0) < 0) { stop(e); return NULL; }
  if (kind < 0) {
    setup->length = measured(e, c->extradata, (uint64_t)c->extradata_size);
    setup->data = e->bytes;
  }
  return e;
}

static uint64_t encode(Encoder *e, const MXEVideoTarget *from, int key, MXEVideoBytes *out) {
  AVCodecContext *c = e->context;
  AVFrame *f = e->frame;
  int full = 0;
  enum AVPixelFormat format = mxe_video_format(from->format, &full);
  *out = (MXEVideoBytes){0};
  if (format == AV_PIX_FMT_NONE || av_frame_make_writable(f) < 0) return 0;
  e->scale = sws_getCachedContext(e->scale, from->width, from->height, format, c->width, c->height, c->pix_fmt,
                                  from->width == c->width && from->height == c->height ? SWS_POINT : SWS_BICUBIC, NULL, NULL, NULL);
  if (!e->scale) return 0;
  const int *k = sws_getCoefficients(e->matrix);
  sws_setColorspaceDetails(e->scale, k, full, k, 0, 0, 1 << 16, 1 << 16);
  int rows[4];
  for (int i = 0; i < 4; i++) rows[i] = (int)from->row[i];
  if (sws_scale(e->scale, (const uint8_t *const *)from->plane, rows, 0, from->height, f->data, f->linesize) <= 0) return 0;
  f->pts = e->count++;
  f->pict_type = key ? AV_PICTURE_TYPE_I : AV_PICTURE_TYPE_NONE;
  av_packet_unref(e->packet);
  if (avcodec_send_frame(c, f) < 0 || avcodec_receive_packet(c, e->packet) < 0) return 0;
  AVPacket *p = e->packet;
  out->key = (p->flags & AV_PKT_FLAG_KEY) != 0;
  if (c->codec_id == AV_CODEC_ID_H264) {
    out->length = measured(e, p->data, (uint64_t)p->size);
    out->data = e->bytes;
  } else {
    out->length = (uint64_t)p->size;
    out->data = p->data;
  }
  return out->length != 0;
}

uint64_t mxe_video_encoder(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
  switch (call) {
    case MXE_VIDEO_WRITES: return find((uint32_t)a) != NULL;
    case MXE_VIDEO_BEGIN: return (uint64_t)begin((const MXEVideoEncoding *)a, (MXEVideoBytes *)b);
    case MXE_VIDEO_WRITE: return encode((Encoder *)a, (const MXEVideoTarget *)b, c != 0, (MXEVideoBytes *)d);
    case MXE_VIDEO_END: if (a) stop((Encoder *)a); return 1;
  }
  return 0;
}
