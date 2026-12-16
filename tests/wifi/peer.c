/* SPDX-License-Identifier: MIT
 * Independent test oracle. Only stdin/stdout pipes and in-memory BIOs.
 * stdin:  u32be length, TLS records
 * stdout: u8 completed, u32be length, TLS records, [64-byte exporter]
 */
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <stdint.h>
#include <string.h>
#include <stdio.h>

static int serve(SSL_CTX *ctx, int mutual)
{
    if (!SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION) ||
        !SSL_CTX_set_max_proto_version(ctx, TLS1_2_VERSION) ||
        !SSL_CTX_use_certificate_file(ctx, "server.pem", SSL_FILETYPE_PEM) ||
        !SSL_CTX_use_PrivateKey_file(ctx, "server.key", SSL_FILETYPE_PEM) ||
        !SSL_CTX_load_verify_locations(ctx, "ca.pem", NULL)) return 0;
    SSL_CTX_set_options(ctx, SSL_OP_NO_TICKET);
    if (mutual)
        SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER | SSL_VERIFY_FAIL_IF_NO_PEER_CERT, NULL);
    SSL *s = SSL_new(ctx);
    if (!s) return 0;
    BIO *in = BIO_new(BIO_s_mem()), *out = BIO_new(BIO_s_mem());
    SSL_set_bio(s, in, out);
    SSL_set_accept_state(s);
    int ok = 0;
    while (in && out) {
        uint8_t buf[65536], h[4];
        if (fread(h, 1, sizeof h, stdin) != sizeof h) {
            ok = feof(stdin);
            break;
        }
        uint32_t len = ((uint32_t)h[0]<<24) | (h[1]<<16) | (h[2]<<8) | h[3];
        if (!len || len > sizeof buf || fread(buf, 1, len, stdin) != len ||
            BIO_write(in, buf, len) != (int)len) break;
        int rc = SSL_do_handshake(s);
        if (rc != 1 && SSL_get_error(s, rc) != SSL_ERROR_WANT_READ) break;
        size_t n = BIO_ctrl_pending(out);
        if (!n || n > sizeof buf || BIO_read(out, buf, n) != (int)n) break;
        uint8_t header[] = { rc == 1, n>>24, n>>16, n>>8, n };
        if (fwrite(header, 1, sizeof header, stdout) != sizeof header ||
            fwrite(buf, 1, n, stdout) != n) break;
        if (rc == 1) {
            static const char label[] = "client EAP encryption";
            const char *name = SSL_get_servername(s, TLSEXT_NAMETYPE_host_name);
            uint8_t expected[64];
            if (!name || strcmp(name, "radius.test") ||
                (mutual && SSL_get_verify_result(s) != X509_V_OK) ||
                !SSL_export_keying_material(s, expected, sizeof expected,
                    label, sizeof label - 1, NULL, 0, 0)) break;
            ok = fwrite(expected, 1, sizeof expected, stdout) == sizeof expected;
            OPENSSL_cleanse(expected, sizeof expected);
            break;
        }
        fflush(stdout);
    }
    SSL_free(s);
    return ok;
}

int main(int argc, char **argv)
{
    SSL_CTX *ctx = SSL_CTX_new(TLS_server_method());
    int ok = ctx && serve(ctx, argc == 2 && !strcmp(argv[1], "mutual"));
    if (!ok) ERR_print_errors_fp(stderr);
    SSL_CTX_free(ctx);
    return ok ? 0 : 1;
}
