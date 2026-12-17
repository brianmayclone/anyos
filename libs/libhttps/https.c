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

static const br_x509_trust_anchor anchors[] = {
#include "anchors.inc"
};

struct session {
    br_ssl_client_context client;
    br_x509_minimal_context validator;
    unsigned char io[BR_SSL_BUFSIZE_BIDI];
    br_sslio_context stream;
};
_Static_assert(_Alignof(struct session) <= 8, "session alignment");

size_t https_tls_size(void) { return sizeof(struct session); }

int https_tls_init(struct session *s, const char *name, const unsigned char *entropy,
                uint32_t days, uint32_t seconds, void *ctx,
                int (*rd)(void *, unsigned char *, size_t),
                int (*wr)(void *, const unsigned char *, size_t))
{
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
    };
    br_ssl_client_init_full(&s->client, &s->validator, anchors, sizeof anchors / sizeof anchors[0]);
    br_x509_minimal_set_time(&s->validator, days, seconds);
    br_x509_minimal_set_minrsa(&s->validator, 256);
    br_ssl_engine_context *eng = &s->client.eng;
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
