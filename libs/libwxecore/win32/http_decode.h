// SPDX-License-Identifier: MIT
// Decode a single HTTP content coding after the helper removes transfer
// framing. Only the decoded bytes are visible to InternetQueryDataAvailable.
#define Z_SOLO
#include "../../../third_party/libgit2/deps/zlib/zlib.h"

typedef struct HttpDecoder {
    z_stream stream;
    u32 offset, error;
    int gzip, ended;
    unsigned char input[8192], output[8192];
} HttpDecoder;

static void *http_alloc(void *unused, unsigned n, unsigned width) {
    (void)unused;
    return width && n <= UINT32_MAX / width ? malloc(n * width) : NULL;
}
static void http_free(void *unused, void *data) {
    (void)unused;
    free(data);
}
static void reset_decoder(Http *p) {
    if (!p->decoder) return;
    inflateEnd(&p->decoder->stream);
    free(p->decoder);
    p->decoder = NULL;
}

// Inspect complete comma-separated tokens across repeated fields. A zero
// quality value explicitly excludes the corresponding coding.
static int coding_token(const char *raw, const char *key, const char *token) {
    u32 n;
    const char *s;
    for (u32 i = 0; (s = header(raw, key, i, &n)); ++i) {
        const char *end = s + n;
        while (s < end) {
            while (s < end && (*s == ' ' || *s == '\t' || *s == ',')) ++s;
            const char *word = s;
            while (s < end && *s != ',' && *s != ';' && *s != ' ' && *s != '\t') ++s;
            int match = same(token, word, s - word);
            while (s < end && *s != ',') {
                if (*s++ != ';' || !match) continue;
                while (s < end && (*s == ' ' || *s == '\t')) ++s;
                if (end - s >= 3 && (*s | 32) == 'q' && s[1] == '=' && s[2] == '0') {
                    s += 3;
                    if (s < end && *s == '.') ++s;
                    while (s < end && *s == '0') ++s;
                    match = s < end && *s >= '1' && *s <= '9';
                }
            }
            if (match) return 1;
        }
    }
    return 0;
}

static u32 prepare_decoder(Http *p) {
    if (!p->decoding || p->status == 204 || p->status == 304 || same("HEAD", p->method, length(p->method)))
        return 0;
    u32 n, extra;
    const char *encoding = header(p->response, "Content-Encoding", 0, &n);
    if (!encoding || header(p->response, "Content-Encoding", 1, &extra))
        return 0;
    int bits = same("gzip", encoding, n) ? 31 : same("deflate", encoding, n) ? 15 : 0;
    if (!bits || !coding_token(p->headers, "Accept-Encoding", bits == 31 ? "gzip" : "deflate") ||
        header(p->response, "Content-Range", 0, &extra) ||
        coding_token(p->response, "Cache-Control", "no-transform"))
        return 0;
    HttpDecoder *d = malloc(sizeof *d);
    if (!d) return 8;
    d->stream = (z_stream){.zalloc = http_alloc, .zfree = http_free};
    d->gzip = bits == 31;
    d->offset = d->error = d->ended = 0;
    if (inflateInit2(&d->stream, bits) != Z_OK) {
        free(d);
        return 8;
    }
    p->decoder = d;
    discard(p->response, "Content-Encoding");
    discard(p->response, "Content-Length");
    return 0;
}

// A frame can contain just part of the header or trailer. Never return
// zero bytes as EOF until both the codec and the transport have finished.
static u32 decode_chunk(Http *p) {
    HttpDecoder *d = p->decoder;
    z_stream *z = &d->stream;
    if (d->error) return d->error;
    d->offset = 0;
    z->next_out = d->output;
    z->avail_out = sizeof d->output;
    while (!p->remaining) {
        if (!z->avail_in) {
            u32 n;
            d->error = next_chunk(p, &n);
            if (d->error) return d->error;
            if (!n) {
                if (!d->ended) return d->error = 12175; // ERROR_INTERNET_DECODING_FAILED
                p->eof = 1;
                return 0;
            }
            if (!read_all(p->rx, d->input, n)) return d->error = 12030;
            z->next_in = d->input;
            z->avail_in = n;
        }
        if (d->ended) {
            // Only gzip permits consecutive members. Wait for actual input
            // before resetting so the final trailer can be followed by EOF.
            // inflateReset keeps the unconsumed input and output pointers.
            if (!d->gzip || inflateReset(z) != Z_OK) return d->error = 12175;
            d->ended = 0;
        }
        int result = inflate(z, Z_NO_FLUSH);
        if (result == Z_STREAM_END)
            d->ended = 1;
        else if (result != Z_OK)
            return d->error = result == Z_MEM_ERROR ? 8 : 12175;
        p->remaining = sizeof d->output - z->avail_out;
    }
    return 0;
}
