// libcompression: one interface for several methods. Here only COMPRESSION_ZLIB
// works, which is deflate without header. The others are refused at the start.
#include <compression.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include "../../../third_party/zlib/zlib.h"

typedef struct { z_stream z; compression_stream_operation what; int ended; } State;

compression_status compression_stream_init(compression_stream *s, compression_stream_operation what, compression_algorithm how) {
  if (!s) return COMPRESSION_STATUS_ERROR;
  s->state = NULL;
  if (how != COMPRESSION_ZLIB || (what != COMPRESSION_STREAM_ENCODE && what != COMPRESSION_STREAM_DECODE)) return COMPRESSION_STATUS_ERROR;
  State *t = calloc(1, sizeof *t);
  if (!t) return COMPRESSION_STATUS_ERROR;
  t->what = what;
  const int r = what == COMPRESSION_STREAM_ENCODE ? deflateInit2(&t->z, 5, Z_DEFLATED, -15, 8, Z_DEFAULT_STRATEGY) : inflateInit2(&t->z, -15);
  if (r != Z_OK) { free(t); return COMPRESSION_STATUS_ERROR; }
  s->state = t;
  return COMPRESSION_STATUS_OK;
}

compression_status compression_stream_process(compression_stream *s, int flags) {
  State *t = s ? s->state : NULL;
  if (!t) return COMPRESSION_STATUS_ERROR;
  if (t->ended) return COMPRESSION_STATUS_END;
  const int last = flags & COMPRESSION_STREAM_FINALIZE;
  for (;;) {
    const uInt in = (uInt)(s->src_size < UINT_MAX ? s->src_size : UINT_MAX), out = (uInt)(s->dst_size < UINT_MAX ? s->dst_size : UINT_MAX);
    t->z.next_in = (Bytef *)s->src_ptr; t->z.avail_in = in;
    t->z.next_out = s->dst_ptr; t->z.avail_out = out;
    const int r = t->what == COMPRESSION_STREAM_ENCODE ? deflate(&t->z, last && in == s->src_size ? Z_FINISH : Z_NO_FLUSH) : inflate(&t->z, Z_NO_FLUSH);
    const uInt took = in - t->z.avail_in, gave = out - t->z.avail_out;
    s->src_ptr += took; s->src_size -= took;
    s->dst_ptr += gave; s->dst_size -= gave;
    if (r == Z_STREAM_END) { t->ended = 1; return COMPRESSION_STATUS_END; }
    if (r != Z_OK && r != Z_BUF_ERROR) return COMPRESSION_STATUS_ERROR;
    if (!s->dst_size) return COMPRESSION_STATUS_OK;
    // Nothing more comes, and the data has no end: it was cut off.
    if (!s->src_size && (!last || t->what == COMPRESSION_STREAM_DECODE)) return last ? COMPRESSION_STATUS_ERROR : COMPRESSION_STATUS_OK;
    if (!took && !gave) return COMPRESSION_STATUS_ERROR;
  }
}

compression_status compression_stream_destroy(compression_stream *s) {
  State *t = s ? s->state : NULL;
  if (!t) return COMPRESSION_STATUS_ERROR;
  if (t->what == COMPRESSION_STREAM_ENCODE) deflateEnd(&t->z); else inflateEnd(&t->z);
  free(t);
  s->state = NULL;
  return COMPRESSION_STATUS_OK;
}

size_t compression_encode_scratch_buffer_size(compression_algorithm how) { return 1; }
size_t compression_decode_scratch_buffer_size(compression_algorithm how) { return 1; }

// Encoding gives 0 if the room is too small. Decoding then gives what fits.
static size_t whole(uint8_t *to, size_t room, const uint8_t *from, size_t n, compression_stream_operation what, compression_algorithm how) {
  compression_stream s;
  if (compression_stream_init(&s, what, how) != COMPRESSION_STATUS_OK) return 0;
  s.dst_ptr = to; s.dst_size = room; s.src_ptr = from; s.src_size = n;
  const compression_status r = compression_stream_process(&s, COMPRESSION_STREAM_FINALIZE);
  compression_stream_destroy(&s);
  return r == COMPRESSION_STATUS_END || (r == COMPRESSION_STATUS_OK && what == COMPRESSION_STREAM_DECODE) ? room - s.dst_size : 0;
}
size_t compression_encode_buffer(uint8_t *to, size_t room, const uint8_t *from, size_t n, void *scratch, compression_algorithm how) { return whole(to, room, from, n, COMPRESSION_STREAM_ENCODE, how); }
size_t compression_decode_buffer(uint8_t *to, size_t room, const uint8_t *from, size_t n, void *scratch, compression_algorithm how) { return whole(to, room, from, n, COMPRESSION_STREAM_DECODE, how); }
