#include "aac.h"
#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <stdlib.h>
#include <string.h>

struct MXEAac {
  AVCodecContext *context;
  AVFrame *frame;
  AVPacket *packet;
  int64_t at;
  int ended;
};

void mxe_aac_close(MXEAac *a) {
  if (!a) return;
  avcodec_free_context(&a->context);
  av_frame_free(&a->frame);
  av_packet_free(&a->packet);
  free(a);
}

static MXEAac *begin(const AVCodec *codec) {
  MXEAac *a = calloc(1, sizeof *a);
  if (!a) return NULL;
  a->context = codec ? avcodec_alloc_context3(codec) : NULL;
  a->frame = av_frame_alloc();
  a->packet = av_packet_alloc();
  if (a->context && a->frame && a->packet) return a;
  mxe_aac_close(a);
  return NULL;
}

MXEAac *mxe_aac_encoder(int rate, int channels, int bits_per_second) {
  if (channels < 1 || channels > MXE_AAC_CHANNELS) return NULL;
  av_log_set_level(AV_LOG_QUIET);
  MXEAac *a = begin(avcodec_find_encoder(AV_CODEC_ID_AAC));
  if (!a) return NULL;
  AVCodecContext *c = a->context;
  c->sample_fmt = AV_SAMPLE_FMT_FLTP;
  c->sample_rate = rate;
  c->bit_rate = bits_per_second;
  c->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
  // Five channels have the bass one missing, not a side.
  if (channels == 5) c->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_5POINT0_BACK;
  else if (channels == 6) c->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_5POINT1_BACK;
  else if (channels == 3) c->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_SURROUND;
  else av_channel_layout_default(&c->ch_layout, channels);
  if (avcodec_open2(c, NULL, NULL) < 0 || c->frame_size != MXE_AAC_FRAMES) {
    mxe_aac_close(a);
    return NULL;
  }
  return a;
}

int mxe_aac_delay(const MXEAac *a) { return a->context->initial_padding; }
int mxe_aac_rate(const MXEAac *a) { return a->context->sample_rate; }

int mxe_aac_config(const MXEAac *a, uint8_t *out, int room) {
  int length = a->context->extradata_size;
  if (length > room) return 0;
  memcpy(out, a->context->extradata, length);
  return length;
}

int mxe_aac_encode(MXEAac *a, float *const *samples, int count, uint8_t *out, int room) {
  AVCodecContext *c = a->context;
  if (samples && count > 0) {
    av_frame_unref(a->frame);
    a->frame->nb_samples = count;
    a->frame->format = c->sample_fmt;
    a->frame->sample_rate = c->sample_rate;
    a->frame->pts = a->at;
    if (av_channel_layout_copy(&a->frame->ch_layout, &c->ch_layout) < 0 || av_frame_get_buffer(a->frame, 0) < 0) return -1;
    for (int k = 0; k < c->ch_layout.nb_channels; k++) memcpy(a->frame->extended_data[k], samples[k], count * sizeof(float));
    a->at += count;
    int error = avcodec_send_frame(c, a->frame);
    av_frame_unref(a->frame);
    if (error < 0) return -1;
  } else if (!a->ended) {
    a->ended = 1;
    if (avcodec_send_frame(c, NULL) < 0) return -1;
  }
  int error = avcodec_receive_packet(c, a->packet);
  if (error == AVERROR(EAGAIN) || error == AVERROR_EOF) return 0;
  if (error < 0) return -1;
  int length = a->packet->size;
  if (length > room) length = -1;
  else memcpy(out, a->packet->data, length);
  av_packet_unref(a->packet);
  return length;
}

MXEAac *mxe_aac_decoder(const uint8_t *config, int length) {
  av_log_set_level(AV_LOG_QUIET);
  if (length < 2 || length > 1024) return NULL;
  MXEAac *a = begin(avcodec_find_decoder(AV_CODEC_ID_AAC));
  if (!a) return NULL;
  a->context->extradata = av_mallocz(length + AV_INPUT_BUFFER_PADDING_SIZE);
  if (a->context->extradata) {
    memcpy(a->context->extradata, config, length);
    a->context->extradata_size = length;
    if (avcodec_open2(a->context, NULL, NULL) >= 0) return a;
  }
  mxe_aac_close(a);
  return NULL;
}

int mxe_aac_decode(MXEAac *a, const uint8_t *packet, int length) {
  // Decoders read a little behind the end.
  if (length <= 0 || length > 1 << 20 || av_new_packet(a->packet, length) < 0) return -1;
  memcpy(a->packet->data, packet, length);
  int error = avcodec_send_packet(a->context, a->packet);
  av_packet_unref(a->packet);
  if (error < 0) return -1;
  error = avcodec_receive_frame(a->context, a->frame);
  if (error == AVERROR(EAGAIN)) return 0;
  if (error < 0 || a->frame->format != AV_SAMPLE_FMT_FLTP) return -1;
  return a->frame->nb_samples;
}

const float *mxe_aac_samples(const MXEAac *a, int channel) {
  return channel >= 0 && channel < a->frame->ch_layout.nb_channels ? (const float *)a->frame->extended_data[channel] : NULL;
}

void mxe_aac_reset(MXEAac *a) { avcodec_flush_buffers(a->context); }
