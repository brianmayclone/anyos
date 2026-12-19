// SPDX-License-Identifier: MIT
// Verify possession of the leaf key with ECDHE, then require application
// approval of its exact SHA-256 digest before allowing any RDP traffic.
#include <bearssl.h>
#include <string.h>

struct verifier {
    const br_x509_class *vtable;
    br_x509_decoder_context leaf;
    br_sha256_context digest;
    unsigned char fingerprint[32];
    unsigned char der[16384];
    size_t size;
    unsigned count;
    int valid;
};

static struct {
    br_ssl_client_context client;
    br_x509_minimal_context defaults;
    struct verifier check;
    br_sslio_context io;
    unsigned char buffer[BR_SSL_BUFSIZE_BIDI];
} session;

static void chain(const br_x509_class **ctx, const char *name) {
    (void)name;
    struct verifier *v = (struct verifier *)ctx;
    v->size = 0;
    v->count = v->valid = 0;
    br_x509_decoder_init(&v->leaf, NULL, NULL);
    br_sha256_init(&v->digest);
}
static void cert(const br_x509_class **ctx, uint32_t len) {
    (void)len;
    ((struct verifier *)ctx)->count++;
}
static void append(const br_x509_class **ctx, const unsigned char *data, size_t n) {
    struct verifier *v = (struct verifier *)ctx;
    if (v->count != 1) return;
    if (n > sizeof v->der - v->size) {
        v->size=sizeof v->der;
        return;
    }
    memcpy(v->der+v->size,data,n);
    v->size+=n;
    br_sha256_update(&v->digest, data, n);
    br_x509_decoder_push(&v->leaf, data, n);
}
static void end_cert(const br_x509_class **ctx) {
    struct verifier *v = (struct verifier *)ctx;
    if (v->count != 1) return;
    br_sha256_out(&v->digest, v->fingerprint);
    v->valid = v->size < sizeof v->der && br_x509_decoder_get_pkey(&v->leaf) != NULL;
}
static unsigned end_chain(const br_x509_class **ctx) {
    return ((struct verifier *)ctx)->valid ? 0 : BR_ERR_X509_NOT_TRUSTED;
}
static const br_x509_pkey *key(const br_x509_class *const *ctx, unsigned *usage) {
    struct verifier *v = (struct verifier *)ctx;
    if (usage) *usage = BR_KEYTYPE_SIGN;
    return v->valid ? br_x509_decoder_get_pkey(&v->leaf) : NULL;
}
static const br_x509_class pinned = {sizeof(struct verifier), chain, cert, append, end_cert, end_chain, key};

extern int client_recv(void *, unsigned char *, size_t);
extern int client_send(void *, const unsigned char *, size_t);

extern int client_trust(void *, const unsigned char *);

int client_start(void *socket, const unsigned char seed[48]) {
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
    };
    br_ssl_client_context *c = &session.client;
    br_ssl_client_init_full(c, &session.defaults, NULL, 0);
    session.check.vtable = &pinned;
    br_ssl_engine_set_x509(&c->eng, &session.check.vtable);
    br_ssl_engine_set_versions(&c->eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_set_suites(&c->eng, suites, sizeof suites / sizeof suites[0]);
    br_ssl_engine_add_flags(&c->eng, BR_OPT_NO_RENEGOTIATION);
    br_ssl_engine_set_buffer(&c->eng, session.buffer, sizeof session.buffer, 1);
    br_ssl_engine_inject_entropy(&c->eng, seed, 48);
    if (!br_ssl_client_reset(c, NULL, 0)) return 0;
    br_sslio_init(&session.io, &c->eng, client_recv, socket, client_send, socket);
    return br_sslio_flush(&session.io) == 0 && session.check.valid
        && client_trust(socket, session.check.fingerprint);
}

size_t client_leaf(const unsigned char **der) {
    *der = session.check.der;
    return session.check.valid ? session.check.size : 0;
}

int client_pending(void) {
    return (br_ssl_engine_current_state(&session.client.eng) & (BR_SSL_RECVAPP | BR_SSL_CLOSED)) != 0;
}
int client_read(void *dst, size_t n) {
    return br_sslio_read_all(&session.io, dst, n) == 0;
}
int client_write(const void *src, size_t n) {
    return br_sslio_write_all(&session.io, src, n) == 0 && br_sslio_flush(&session.io) == 0;
}
void client_clear(void) {
    volatile unsigned char *p = (volatile unsigned char *)&session;
    for (size_t n = sizeof session; n; n--) *p++ = 0;
}
