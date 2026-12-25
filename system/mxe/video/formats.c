#include "formats.h"
#include <libavutil/cpu.h>
#include <stddef.h>

// The format of Core Video, that of FFmpeg, and whether all values from 0 are used.
static const struct { uint32_t name; enum AVPixelFormat format; int full; } formats[] = {
  {F('4', '2', '0', 'v'), AV_PIX_FMT_NV12, 0}, {F('4', '2', '0', 'f'), AV_PIX_FMT_NV12, 1}, {F('4', '2', '2', 'v'), AV_PIX_FMT_NV16, 0}, {F('4', '2', '2', 'f'), AV_PIX_FMT_NV16, 1},
  {F('4', '4', '4', 'v'), AV_PIX_FMT_NV24, 0}, {F('4', '4', '4', 'f'), AV_PIX_FMT_NV24, 1}, {F('x', '4', '2', '0'), AV_PIX_FMT_P010LE, 0}, {F('x', 'f', '2', '0'), AV_PIX_FMT_P010LE, 1},
  {F('x', '4', '2', '2'), AV_PIX_FMT_P210LE, 0}, {F('x', 'f', '2', '2'), AV_PIX_FMT_P210LE, 1}, {F('x', '4', '4', '4'), AV_PIX_FMT_P410LE, 0}, {F('x', 'f', '4', '4'), AV_PIX_FMT_P410LE, 1},
  {F('s', 'v', '2', '2'), AV_PIX_FMT_P216LE, 0}, {F('s', 'v', '4', '4'), AV_PIX_FMT_P416LE, 0}, {F('y', '4', '2', '0'), AV_PIX_FMT_YUV420P, 0}, {F('f', '4', '2', '0'), AV_PIX_FMT_YUV420P, 1},
  {F('2', 'v', 'u', 'y'), AV_PIX_FMT_UYVY422, 0}, {F('y', 'u', 'v', 's'), AV_PIX_FMT_YUYV422, 0}, {F('y', 'u', 'v', 'f'), AV_PIX_FMT_YUYV422, 1},
  {F('B', 'G', 'R', 'A'), AV_PIX_FMT_BGRA, 1}, {32, AV_PIX_FMT_ARGB, 1}, {F('R', 'G', 'B', 'A'), AV_PIX_FMT_RGBA, 1}, {F('A', 'B', 'G', 'R'), AV_PIX_FMT_ABGR, 1},
};

enum AVPixelFormat mxe_video_format(uint32_t name, int *full) {
  for (size_t n = 0; n < sizeof formats / sizeof *formats; n++) if (formats[n].name == name) { *full = formats[n].full; return formats[n].format; }
  return AV_PIX_FMT_NONE;
}

int mxe_video_threads(void) {
  int most = av_cpu_count();
  return most > 8 ? 8 : most;
}

uint64_t mxe_video(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
  return call >= MXE_VIDEO_WRITES ? mxe_video_encoder(call, a, b, c, d) : mxe_video_decoder(call, a, b, c, d);
}
