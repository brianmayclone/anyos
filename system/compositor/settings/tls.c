#include "../login/tls.c"

// Discover the LDAPS leaf without binding. A managed CA is authoritative:
// never offer manual trust when a configured anchor rejects the peer.
static unsigned char issuer[2048];
static size_t issuer_len;
static void capture_dn(void *ignored, const void *buf, size_t n) {
    (void)ignored;
    if (n > sizeof issuer - issuer_len) { issuer_len = sizeof issuer; return; }
    memcpy(issuer + issuer_len, buf, n);
    issuer_len += n;
}
static void capture_cert(const br_x509_class **ctx, uint32_t len) {
    session.check.count++;
    br_x509_minimal_vtable.start_cert(ctx, len);
}
static void capture_bytes(const br_x509_class **ctx, const unsigned char *p, size_t n) {
    if (session.check.count == 1) br_sha256_update(&session.check.digest, p, n);
    br_x509_minimal_vtable.append(ctx, p, n);
}
int directory_probe(void *socket, const unsigned char seed[48], const char *name,
                    const unsigned char *ca, size_t size, uint32_t days,
                    uint32_t seconds, unsigned char pin[32]) {
    br_x509_decoder_context dec;
    br_x509_trust_anchor anchor;
    br_x509_class validator = br_x509_minimal_vtable;
    br_ssl_client_context *c = &session.client;
    if (size) {
        issuer_len = 0;
        br_x509_decoder_init(&dec, capture_dn, NULL);
        br_x509_decoder_push(&dec, ca, size);
        const br_x509_pkey *pk = br_x509_decoder_get_pkey(&dec);
        if (!pk || !br_x509_decoder_isCA(&dec) || !issuer_len || issuer_len >= sizeof issuer) return 0;
        anchor.dn.data = issuer;
        anchor.dn.len = issuer_len;
        anchor.flags = BR_X509_TA_CA;
        anchor.pkey = *pk;
        br_ssl_client_init_full(c, &session.defaults, &anchor, 1);
        br_x509_minimal_set_time(&session.defaults, days, seconds);
        br_x509_minimal_set_minrsa(&session.defaults, 2048 / 8);
        validator.start_cert = capture_cert;
        validator.append = capture_bytes;
        session.defaults.vtable = &validator;
        session.check.count = 0;
        br_sha256_init(&session.check.digest);
    } else {
        br_ssl_client_init_full(c, &session.defaults, NULL, 0);
        session.check.vtable = &pinned;
        br_ssl_engine_set_x509(&c->eng, &session.check.vtable);
    }
    br_ssl_engine_set_versions(&c->eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_add_flags(&c->eng, BR_OPT_NO_RENEGOTIATION);
    br_ssl_engine_set_buffer(&c->eng, session.buffer, sizeof session.buffer, 1);
    br_ssl_engine_inject_entropy(&c->eng, seed, 48);
    if (!br_ssl_client_reset(c, name, 0)) return 0;
    br_sslio_init(&session.io, &c->eng, client_recv, socket, client_send, socket);
    if (br_sslio_flush(&session.io) != 0 || !session.check.count) return 0;
    if (size) br_sha256_out(&session.check.digest, pin);
    else memcpy(pin, session.check.fingerprint, 32);
    return 1;
}
