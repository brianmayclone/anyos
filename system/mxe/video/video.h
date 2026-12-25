// Films for macOS programs, decoded and encoded on the processor of the computer and not through the translation of ARM64.
#pragma once
#include <stdint.h>

enum MXEVideoCall { MXE_VIDEO_OPEN = 1, MXE_VIDEO_DECODE, MXE_VIDEO_COPY, MXE_VIDEO_CLOSE, MXE_VIDEO_KNOWS, MXE_VIDEO_CONVERT, MXE_VIDEO_WRITES, MXE_VIDEO_BEGIN, MXE_VIDEO_WRITE, MXE_VIDEO_END };

typedef struct MXEVideoFormat {
  uint32_t codec;         ///< four letters as in a film: 'avc1', 'hvc1', 'apcn', ...
  int32_t width, height;
  uint32_t bytes;         ///< of `setup`
  const uint8_t *setup;   ///< contents of the box 'avcC' or 'hvcC', may be NULL
  uint32_t threads;       ///< 0: as many as there are processors, at most 8
} MXEVideoFormat;

typedef struct MXEVideoPicture {
  int32_t width, height;
  uint32_t bits, across, down;  ///< of a sample, and how many pixels share a colour: 2 and 2 for 4:2:0
  uint32_t full, alpha, key;    ///< not zero: all values from 0 are used; there is transparency; stands on its own
  int32_t primaries, transfer, matrix;  ///< numbers of ITU-T H.273
} MXEVideoPicture;

typedef struct MXEVideoTarget {
  uint32_t format;              ///< of Core Video: '420v', 'x422', 'BGRA', ...
  int32_t width, height;
  uint8_t *plane[4];
  uint64_t row[4];
} MXEVideoTarget;

typedef struct MXEVideoEncoding {
  uint32_t codec;               ///< 'avc1', 'apcn', ...
  int32_t width, height;
  uint32_t rate, scale;         ///< pictures in `scale` seconds
  uint32_t distance;            ///< pictures from one that stands on its own to the next, 0: the encoder decides
  uint32_t profile;             ///< of H.264: 66, 77 or 100
  uint64_t bits;                ///< in a second, 0: as many as fit the size
  int32_t primaries, transfer, matrix;  ///< numbers of ITU-T H.273, 2 if unknown
} MXEVideoEncoding;

/// Bytes that belong to the encoder. They change with the next call.
typedef struct MXEVideoBytes {
  const uint8_t *data;
  uint64_t length;
  uint32_t key;                 ///< not zero: the picture stands on its own
} MXEVideoBytes;

/// MXE_VIDEO_KNOWS(codec) -> 1 if there is a decoder
/// MXE_VIDEO_OPEN(MXEVideoFormat *) -> decoder or 0
/// MXE_VIDEO_DECODE(decoder, bytes, length, MXEVideoPicture *) -> 1 with a picture, 0 without one, 2 if the data is damaged
/// MXE_VIDEO_COPY(decoder, MXEVideoTarget *) -> 1 if the last picture was written, 0 if the format is unknown
/// MXE_VIDEO_CLOSE(decoder)
/// MXE_VIDEO_CONVERT(from, to, matrix of the first, of the second) -> 1 if the picture was written in the other format and size
/// MXE_VIDEO_WRITES(codec) -> 1 if there is an encoder
/// MXE_VIDEO_BEGIN(MXEVideoEncoding *, MXEVideoBytes *) -> encoder or 0. The bytes are the parameter sets of H.264, each after its length in four bytes
/// MXE_VIDEO_WRITE(encoder, MXEVideoTarget *, not zero: stands on its own, MXEVideoBytes *) -> 1 with the bytes of this picture
/// MXE_VIDEO_END(encoder)
uint64_t mxe_video(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);
