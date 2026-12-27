/* Part of the macOS interface that MXE provides. Written from the documentation. */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <sys/cdefs.h>
__BEGIN_DECLS
typedef enum {
  COMPRESSION_LZ4 = 0x100, COMPRESSION_LZ4_RAW = 0x101, COMPRESSION_ZLIB = 0x205, COMPRESSION_LZMA = 0x306,
  COMPRESSION_LZFSE = 0x801, COMPRESSION_BROTLI = 0xb02
} compression_algorithm;
typedef enum { COMPRESSION_STREAM_ENCODE = 0, COMPRESSION_STREAM_DECODE = 1 } compression_stream_operation;
typedef enum { COMPRESSION_STREAM_FINALIZE = 1 } compression_stream_flags;
typedef enum { COMPRESSION_STATUS_OK = 0, COMPRESSION_STATUS_ERROR = -1, COMPRESSION_STATUS_END = 1 } compression_status;
typedef struct {
  uint8_t *dst_ptr; size_t dst_size;
  const uint8_t *src_ptr; size_t src_size;
  void *state;
} compression_stream;
compression_status compression_stream_init(compression_stream *, compression_stream_operation, compression_algorithm);
compression_status compression_stream_process(compression_stream *, int flags);
compression_status compression_stream_destroy(compression_stream *);
size_t compression_encode_scratch_buffer_size(compression_algorithm);
size_t compression_decode_scratch_buffer_size(compression_algorithm);
size_t compression_encode_buffer(uint8_t *to, size_t room, const uint8_t *from, size_t n, void *scratch, compression_algorithm);
size_t compression_decode_buffer(uint8_t *to, size_t room, const uint8_t *from, size_t n, void *scratch, compression_algorithm);
__END_DECLS
