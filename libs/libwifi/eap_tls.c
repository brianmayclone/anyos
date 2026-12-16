/* SPDX-License-Identifier: MIT
 * TLS 1.2 record engine for a single EAP-TLS association. No sockets,
 * files, implicit trust database or shared client state.
 */
#include <bearssl.h>
#include <string.h>

#ifdef ANYOS_EAP_NATIVE
/* Rust's freestanding memory intrinsics do not include strlen. */
__attribute__((weak,visibility("hidden"))) size_t strlen(const char *s)
{
    size_t n = 0;
    while (s[n]) n++;
    return n;
}
#endif

struct bytes {
    const unsigned char *data;
    size_t len;
};

/* A successful TLS handshake alone does not imply mutual authentication.
 * Record that BearSSL actually signed CertificateVerify for this connection.
 * Both single-certificate providers ignore the list of acceptable CA names.
 */
struct proof {
    const br_ssl_client_certificate_class *vtable;
    const br_ssl_client_certificate_class **provider;
    int signed_verify;
};
typedef const br_ssl_client_certificate_class **auth;

static void no_list(auth p) { (void)p; }
static void no_name(auth p, size_t n) { (void)p; (void)n; }
static void no_dn(auth p, const unsigned char *s, size_t n)
{ (void)p; (void)s; (void)n; }

static void choose(auth p, const br_ssl_client_context *cc,
                   uint32_t types, br_ssl_client_certificate *choice)
{
    auth provider = ((struct proof *)p)->provider;
    (*provider)->choose(provider, cc, types, choice);
}

static size_t sign_verify(auth p, int hash_id, size_t hv_len,
                          unsigned char *data, size_t len)
{
    struct proof *proof = (struct proof *)p;
    auth provider = proof->provider;
    if (hash_id < br_sha256_ID || hash_id > br_sha512_ID) return 0;
    size_t n = (*provider)->do_sign(provider, hash_id, hv_len, data, len);
    proof->signed_verify = n != 0;
    return n;
}

static const br_ssl_client_certificate_class proof_vtable = {
    sizeof(struct proof), no_list, no_name, no_dn, no_list, no_list,
    choose, NULL, sign_verify
};

struct session {
    br_ssl_client_context client;
    br_x509_minimal_context validator;
    br_x509_decoder_context ca;
    br_x509_trust_anchor anchor;
    br_skey_decoder_context key;
    br_x509_certificate chain[8];
    struct proof proof;
    unsigned char dn[4096];
    unsigned char io[BR_SSL_BUFSIZE_BIDI];
};

_Static_assert(_Alignof(struct session) <= _Alignof(uint64_t), "session alignment");

size_t wifi_tls_size(void) { return sizeof(struct session); }

static void append_dn(void *user, const void *buf, size_t len)
{
    struct session *s = user;
    size_t offset = s->anchor.dn.len;
    if (offset > sizeof s->dn || len > sizeof s->dn - offset) {
        s->anchor.dn.len = sizeof s->dn + 1;
        return;
    }
    memcpy(s->dn + offset, buf, len);
    s->anchor.dn.len += len;
}

int wifi_tls_init(struct session *s, const char *name, struct bytes ca,
                  const struct bytes *chain, size_t count, struct bytes key,
                  const unsigned char *random, uint64_t now)
{
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
        BR_TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
    };
    if (count < 1 || count > sizeof s->chain / sizeof s->chain[0]) return 0;
    br_x509_decoder_init(&s->ca, append_dn, s);
    br_x509_decoder_push(&s->ca, ca.data, ca.len);
    const br_x509_pkey *pk = br_x509_decoder_get_pkey(&s->ca);
    if (!pk || !br_x509_decoder_isCA(&s->ca) ||
        !s->anchor.dn.len || s->anchor.dn.len > sizeof s->dn) return 0;
    s->anchor.dn.data = s->dn;
    s->anchor.flags = BR_X509_TA_CA;
    s->anchor.pkey = *pk;
    br_ssl_client_init_full(&s->client, &s->validator, &s->anchor, 1);
    br_x509_minimal_set_time(&s->validator, (uint32_t)(now / 86400) + 719528,
                             (uint32_t)(now % 86400));
    br_x509_minimal_set_minrsa(&s->validator, 256);

    for (size_t i = 0; i < count; ++i) {
        /* BearSSL's certificate API predates const chain buffers. It
         * only reads the certificate bytes while constructing records. */
        s->chain[i].data = (unsigned char *)chain[i].data;
        s->chain[i].data_len = chain[i].len;
    }
    br_skey_decoder_init(&s->key);
    br_skey_decoder_push(&s->key, key.data, key.len);
    const br_rsa_private_key *rsa = br_skey_decoder_get_rsa(&s->key);
    const br_ec_private_key *ec = br_skey_decoder_get_ec(&s->key);
    if (rsa && rsa->n_bitlen >= 2048) {
        br_ssl_client_set_single_rsa(&s->client, s->chain, count, rsa,
                                     br_rsa_pkcs1_sign_get_default());
    } else if (ec && (ec->curve == BR_EC_secp256r1 || ec->curve == BR_EC_secp384r1 ||
                      ec->curve == BR_EC_secp521r1)) {
        br_ssl_client_set_single_ec(&s->client, s->chain, count, ec,
            BR_KEYTYPE_SIGN, 0, br_ec_get_default(), br_ecdsa_sign_asn1_get_default());
    } else {
        return 0;
    }
    s->proof.provider = s->client.client_auth_vtable;
    s->proof.vtable = &proof_vtable;
    br_ssl_client_set_client_certificate(&s->client, &s->proof.vtable);

    br_ssl_engine_context *eng = &s->client.eng;
    br_ssl_engine_set_versions(eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_set_all_flags(eng, BR_OPT_NO_RENEGOTIATION);
    br_ssl_engine_set_suites(eng, suites, sizeof suites / sizeof suites[0]);
    br_ssl_engine_set_buffer(eng, s->io, sizeof s->io, 1);
    br_ssl_engine_inject_entropy(eng, random, 32);
    return br_ssl_client_reset(&s->client, name, 0);
}

/* Drain all available output and consume exactly one EAP TLS flight.
 * Every iteration consumes bytes, emits a record, or returns. */
int wifi_tls_exchange(struct session *s, const unsigned char *input, size_t len,
                      unsigned char *output, size_t cap, size_t *written,
                      unsigned char *msk)
{
    br_ssl_engine_context *eng = &s->client.eng;
    *written = 0;
    for (;;) {
        unsigned state = br_ssl_engine_current_state(eng);
        if (state & (BR_SSL_CLOSED | BR_SSL_RECVAPP)) return 0;
        size_t n;
        if (state & BR_SSL_SENDREC) {
            unsigned char *buf = br_ssl_engine_sendrec_buf(eng, &n);
            if (!buf || !n || n > cap - *written) return 0;
            memcpy(output + *written, buf, n);
            *written += n;
            br_ssl_engine_sendrec_ack(eng, n);
        } else if (state & BR_SSL_SENDAPP) {
            if (len || !s->proof.signed_verify || br_ssl_engine_get_version(eng) != BR_TLS12)
                return 0;
            /* RFC 5216 section 2.3: first 64 bytes, no exporter context. */
            return br_ssl_key_export(eng, msk, 64, "client EAP encryption", NULL, 0) ? 2 : 0;
        } else if (state & BR_SSL_RECVREC) {
            if (!len) return 1;
            unsigned char *buf = br_ssl_engine_recvrec_buf(eng, &n);
            if (!buf || !n) return 0;
            if (n > len) n = len;
            memcpy(buf, input, n);
            input += n;
            len -= n;
            br_ssl_engine_recvrec_ack(eng, n);
        } else {
            return 0;
        }
    }
}
