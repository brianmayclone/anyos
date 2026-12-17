// SPDX-License-Identifier: MIT
// One identity per listener, inherited read-only by forked sessions.
// BearSSL owns the entire TLS state machine and all key operations.
#include <bearssl.h>
#include <string.h>

static struct {
    br_ec_private_key key;
    unsigned char scalar[BR_EC_KBUF_PRIV_MAX_SIZE];
    unsigned char der[384];
    br_x509_certificate crt;
} identity;

static struct {
    br_ssl_server_context server;
    br_sslio_context io;
    unsigned char buffer[BR_SSL_BUFSIZE_BIDI];
} connection;

static void clear(void *ptr, size_t n) {
    volatile unsigned char *p = ptr;
    while (n--) *p++ = 0;
}

void rdp_tls_clear(void) {
    clear(&connection, sizeof connection);
    clear(&identity, sizeof identity);
}

static void sha256(const void *src, size_t n, unsigned char *out) {
    br_sha256_context h;
    br_sha256_init(&h);
    br_sha256_update(&h, src, n);
    br_sha256_out(&h, out);
}

// DER X.509 v1. Issuer and subject CN=anyOS. Authentication is by
// SHA-256 fingerprint, displayed locally in Remote Desktop settings.
int rdp_identity(const unsigned char seed[48], unsigned char fingerprint[32]) {
    const br_ec_impl *ec = br_ec_get_default();
    br_hmac_drbg_context gen;
    br_hmac_drbg_init(&gen, &br_sha256_vtable, seed, 48);
    rdp_tls_clear();
    int ok = br_ec_keygen(&gen.vtable, ec, &identity.key, identity.scalar, BR_EC_secp256r1) == 32;
    clear(&gen, sizeof gen);
    if (!ok) return 0;
    unsigned char point[BR_EC_KBUF_PUB_MAX_SIZE];
    if (br_ec_compute_pub(ec, NULL, point, &identity.key) != 65) return 0;

    static const unsigned char alg[] = {0x30,10,6,8,0x2a,0x86,0x48,0xce,0x3d,4,3,2};
    static const unsigned char cn[] = {0x30,16,0x31,14,0x30,12,6,3,0x55,4,3,12,5,'a','n','y','O','S'};
    static const unsigned char dates[] = "\x30\x1e\x17\x0d" "200101000000Z" "\x17\x0d" "491231235959Z";
    static const unsigned char spki[] = {0x30,89,0x30,19,6,7,0x2a,0x86,0x48,0xce,0x3d,2,1,
                                       6,8,0x2a,0x86,0x48,0xce,0x3d,3,1,7,3,66,0};
    unsigned char *d = identity.der;
    unsigned char *p = d + 4;
    unsigned char *tbs = p;
    *p++ = 0x30; *p++ = 0x81; p++;
    *p++ = 2; *p++ = 16;
    memcpy(p, point + 1, 16);
    p[0] = (p[0] & 0x3f) | 0x40;
    p += 16;
    memcpy(p, alg, sizeof alg); p += sizeof alg;
    memcpy(p, cn, sizeof cn); p += sizeof cn;
    memcpy(p, dates, sizeof dates - 1); p += sizeof dates - 1;
    memcpy(p, cn, sizeof cn); p += sizeof cn;
    memcpy(p, spki, sizeof spki); p += sizeof spki;
    memcpy(p, point, 65); p += 65;
    tbs[2] = p - tbs - 3;
    unsigned char hash[32];
    sha256(tbs, p - tbs, hash);
    memcpy(p, alg, sizeof alg); p += sizeof alg;
    *p++ = 3;
    unsigned char *length = p++;
    *p++ = 0;
    size_t sig = br_ecdsa_i31_sign_asn1(ec, &br_sha256_vtable, hash, &identity.key, p);
    if (!sig || sig > 72) return 0;
    *length = sig + 1;
    p += sig;
    size_t n = p - d - 4;
    // DER requires canonical length encoding even for unusually short signatures.
    if (n < 256) { d++; d[0] = 0x30; d[1] = 0x81; d[2] = n; }
    else { d[0] = 0x30; d[1] = 0x82; d[2] = n >> 8; d[3] = n; }
    identity.crt.data = d;
    identity.crt.data_len = p - d;
    sha256(d, p - d, fingerprint);
    return 1;
}

extern int rdp_recv(void *, unsigned char *, size_t);
extern int rdp_send(void *, const unsigned char *, size_t);

int rdp_tls_start(void *socket, const unsigned char seed[48]) {
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384
    };
    static const uint16_t aes_first[] = {
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256
    };
    if (!identity.crt.data_len) return 0;
    br_ssl_server_context *s = &connection.server;
    br_ssl_server_init_full_ec(s, &identity.crt, 1, BR_KEYTYPE_EC, &identity.key);
    br_ssl_engine_set_versions(&s->eng, BR_TLS12, BR_TLS12);
    int hw = br_aes_x86ni_ctr_get_vtable() != NULL && br_ghash_pclmul_get() != NULL;
    br_ssl_engine_set_suites(&s->eng, hw ? aes_first : suites, sizeof suites / sizeof suites[0]);
    br_ssl_engine_add_flags(&s->eng, BR_OPT_NO_RENEGOTIATION | BR_OPT_ENFORCE_SERVER_PREFERENCES);
    br_ssl_engine_set_buffer(&s->eng, connection.buffer, sizeof connection.buffer, 1);
    br_ssl_engine_inject_entropy(&s->eng, seed, 48);
    if (!br_ssl_server_reset(s)) return 0;
    br_sslio_init(&connection.io, &s->eng, rdp_recv, socket, rdp_send, socket);
    // Drive the handshake before any application data can be decoded.
    return br_sslio_flush(&connection.io) == 0;
}

int rdp_tls_accelerated(void) {
    br_ssl_session_parameters negotiated;
    br_ssl_engine_get_session_parameters(&connection.server.eng, &negotiated);
    uint16_t cipher = negotiated.cipher_suite;
    clear(&negotiated, sizeof negotiated);
    return (cipher == BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 ||
            cipher == BR_TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384) &&
           br_aes_x86ni_ctr_get_vtable() != NULL && br_ghash_pclmul_get() != NULL;
}

int rdp_tls_pending(void) {
    unsigned state = br_ssl_engine_current_state(&connection.server.eng);
    return (state & (BR_SSL_RECVAPP | BR_SSL_CLOSED)) != 0;
}
int rdp_tls_read(void *dst, size_t n) {
    return br_sslio_read_all(&connection.io, dst, n) == 0;
}
int rdp_tls_write(const void *src, size_t n) {
    return br_sslio_write_all(&connection.io, src, n) == 0 && br_sslio_flush(&connection.io) == 0;
}
