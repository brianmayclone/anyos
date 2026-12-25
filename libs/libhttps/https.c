/* SPDX-License-Identifier: MIT */
#include <bearssl.h>
#include <string.h>

#ifdef ANYOS_NATIVE
__attribute__((weak,visibility("hidden"))) size_t strlen(const char *s)
{
    size_t n = 0;
    while (s[n]) n++;
    return n;
}
#endif

enum { CHAIN_BYTES = 65536, CHAIN_COUNT = 16 };

// Judge a server with the common check of anyOS, libtls::check_server. The
// chain holds each certificate as DER behind its length in 32 bits. 0 or the
// negative code of that check.
extern int https_check(const unsigned char *chain, size_t size, const char *name);

// Collects what the server sends. BearSSL proves that the server owns the key
// of the first certificate. Everything else is up to https_check.
struct server {
    const br_x509_class *vtable;
    br_x509_decoder_context leaf;
    const char *name;
    int manual; // The caller judges the certificates later
    int refused;
    int damaged;
    unsigned count;
    size_t start, used;
    unsigned char chain[CHAIN_BYTES];
};

struct session {
    br_ssl_client_context client;
    br_x509_minimal_context unused; // Has no authorities, so it trusts nobody
    struct server server;
    unsigned char io[BR_SSL_BUFSIZE_BIDI];
    br_sslio_context stream;
};
_Static_assert(_Alignof(struct session) <= 8, "session alignment");

static void server_start(const br_x509_class **x, const char *name)
{
    struct server *s = (struct server *)x;
    s->name = name;
    s->refused = s->damaged = 0;
    s->count = 0;
    s->start = s->used = 0;
}
static void server_certificate(const br_x509_class **x, uint32_t size)
{
    struct server *s = (struct server *)x;
    if (s->damaged || !size || s->count == CHAIN_COUNT || size > CHAIN_BYTES - 4 || s->used > CHAIN_BYTES - 4 - size) {
        s->damaged = 1;
        return;
    }
    if (!s->count++) br_x509_decoder_init(&s->leaf, NULL, NULL);
    s->start = s->used;
    memcpy(s->chain + s->used, &size, 4);
    s->used += 4;
}
static void server_append(const br_x509_class **x, const unsigned char *data, size_t n)
{
    struct server *s = (struct server *)x;
    uint32_t size;
    if (s->damaged) return;
    memcpy(&size, s->chain + s->start, 4);
    if (n > size - (s->used - s->start - 4)) {
        s->damaged = 1;
        return;
    }
    memcpy(s->chain + s->used, data, n);
    s->used += n;
    if (s->count == 1) br_x509_decoder_push(&s->leaf, data, n);
}
static void server_end_certificate(const br_x509_class **x)
{
    struct server *s = (struct server *)x;
    uint32_t size;
    if (s->damaged) return;
    memcpy(&size, s->chain + s->start, 4);
    if (s->used - s->start - 4 != size) s->damaged = 1;
}
static unsigned server_end(const br_x509_class **x)
{
    struct server *s = (struct server *)x;
    if (s->damaged || !s->count) return BR_ERR_X509_INVALID_VALUE;
    unsigned error = (unsigned)br_x509_decoder_last_error(&s->leaf);
    if (error) return error;
    if (s->manual) return 0;
    if (!s->name || !*s->name) return BR_ERR_X509_BAD_SERVER_NAME;
    s->refused = https_check(s->chain, s->used, s->name);
    return s->refused ? BR_ERR_X509_NOT_TRUSTED : 0;
}
static const br_x509_pkey *server_key(const br_x509_class *const *x, unsigned *usage)
{
    struct server *s = (struct server *)x;
    if (usage) *usage = BR_KEYTYPE_KEYX | BR_KEYTYPE_SIGN;
    return br_x509_decoder_get_pkey(&s->leaf);
}
static const br_x509_class server_class = {
    sizeof(struct server), server_start, server_certificate, server_append,
    server_end_certificate, server_end, server_key
};

size_t https_tls_size(void) { return sizeof(struct session); }

// The code of https_check if it refused the server, otherwise 0.
int https_tls_refused(const struct session *s) { return s->server.refused; }

// Whether the network ended the session, which says nothing about the server.
int https_tls_lost(const struct session *s)
{
    return br_ssl_engine_last_error(&s->client.eng) == BR_ERR_IO;
}

int https_tls_init(struct session *s, const char *name, const unsigned char *entropy, void *ctx,
                int (*rd)(void *, unsigned char *, size_t),
                int (*wr)(void *, const unsigned char *, size_t))
{
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
    };
    br_ssl_client_init_full(&s->client, &s->unused, NULL, 0);
    br_ssl_engine_context *eng = &s->client.eng;
    s->server.vtable = &server_class;
    br_ssl_engine_set_x509(eng, &s->server.vtable);
    br_ssl_engine_set_versions(eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_set_all_flags(eng, BR_OPT_NO_RENEGOTIATION);
    br_ssl_engine_set_suites(eng, suites, sizeof suites / sizeof suites[0]);
    br_ssl_engine_set_buffer(eng, s->io, sizeof s->io, 1);
    br_ssl_engine_inject_entropy(eng, entropy, 32);
    if (!br_ssl_client_reset(&s->client, name, 0)) return 0;
    br_sslio_init(&s->stream, eng, rd, ctx, wr, ctx);
    return 1;
}

int https_tls_send(struct session *s, const void *buf, size_t len)
{
    return br_sslio_write_all(&s->stream, buf, len) >= 0 && br_sslio_flush(&s->stream) >= 0;
}

int https_tls_read(struct session *s, void *buf, size_t len)
{
    return br_sslio_read(&s->stream, buf, len);
}
