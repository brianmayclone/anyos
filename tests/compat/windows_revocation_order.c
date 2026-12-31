// SPDX-License-Identifier: MIT
// The chain checks of WXE with a system around them that has no network. The
// including build puts the digest of a test root into its copy of the checker.
// Only what the system would answer is replaced here: files, time and web.
#include <stdlib.h>
#include <string.h>
#include <bearssl.h>
#include "authenticode.h"
#include "chain_types.h" // The types of wintrust.h and wintrust.c
#define WIN(name, bytes)
#define DISPATCH_IMPORT

typedef const WxeCertContext *TlsCert;

static struct {
    AuthStore local;
    Bytes store[8], root, uris[8], files[8];
    AuthTime today;
    u32 downloads;
    int server; // The answer of the common check
} test;
static u32 last_error;
static void lock(void) {}
static void unlock(void) {}
u32 GetLastError(void) { return last_error; }
void SetLastError(u32 code) { last_error = code; }
int wxe_check_server(const u8 *chain, u32 size, const char *host) {
    return (void)chain, (void)size, (void)host, test.server;
}

TlsCert CertCreateCertificateContext(u32 encoding, const u8 *data, u32 size) {
    WxeCertContext *c = calloc(1, sizeof *c);
    *c = (WxeCertContext){encoding, data, size, NULL, NULL};
    return c;
}
int CertFreeCertificateContext(TlsCert c) {
    free((void *)c);
    return 1;
}
TlsCert CertEnumCertificatesInStore(uintptr_t store, TlsCert last) {
    u32 at = 0;
    (void)store;
    while (last && test.store[at].p != last->encoded) ++at;
    at += !!last;
    free((void *)last);
    last_error = 0x80092004u;
    return at < 8 && test.store[at].n ? CertCreateCertificateContext(1, test.store[at].p, test.store[at].n) : NULL;
}
u32 GetTickCount(void) { return 0; }
static void fill(AuthTime time, u16 t[8]) {
    const u16 all[] = {time.date / 10000, time.date / 100 % 100, 0, time.date % 100,
                       time.clock / 10000, time.clock / 100 % 100, time.clock % 100, 0};
    memcpy(t, all, sizeof all);
}
void GetSystemTime(u16 *t) { fill(test.today, t); }
int FileTimeToSystemTime(const WxeFileTime *at, u16 *t) { // Here date and clock
    fill((AuthTime){at->low, at->high}, t);
    return 1;
}
void wxe_refresh_trust(void) {}
void wxe_load_trust(AuthStore *store) { *store = test.local; }
void wxe_free_trust(AuthStore *store) { (void)store; }
Bytes wxe_tls_root(u32 index) { return index ? (Bytes){0} : test.root; }
void GetSystemTimeAsFileTime(WxeFileTime *at) { *at = (WxeFileTime){0}; }

static u32 opened, position;
uintptr_t InternetOpenW(const u16 *a, u32 b, const u16 *c, const u16 *d, u32 e) { return (void)a, (void)b, (void)c, (void)d, (void)e, 1; }
uintptr_t InternetOpenUrlW(uintptr_t s, const u16 *url, const u16 *h, u32 n, u32 f, uintptr_t x) {
    (void)s, (void)h, (void)n, (void)f, (void)x;
    ++test.downloads;
    for (u32 i = 0; i < 8; ++i) {
        u32 k = 0;
        while (k < test.uris[i].n && url[k] == test.uris[i].p[k]) ++k;
        if (k && k == test.uris[i].n && !url[k] && test.files[i].n) {
            opened = i;
            position = 0;
            return 2;
        }
    }
    return 0;
}
int InternetReadFile(uintptr_t r, void *out, u32 size, u32 *got) {
    u32 left = test.files[opened].n - position;
    (void)r;
    *got = left < size ? left : size;
    memcpy(out, test.files[opened].p + position, *got);
    position += *got;
    return 1;
}
int InternetCloseHandle(uintptr_t h) { return (void)h, 1; }
int WinHttpSetTimeouts(uintptr_t s, int a, int b, int c, int d) { return (void)s, (void)a, (void)b, (void)c, (void)d, 1; }
int wxe_http_limit(uintptr_t session, uint32_t ms) { return session && ms; }
int WinHttpQueryHeaders(uintptr_t r, u32 l, const u16 *n, void *out, u32 *size, u32 *i) {
    (void)r, (void)l, (void)n, (void)size, (void)i;
    *(u32 *)out = 200;
    return 1;
}
#include "tls_chain.h"

// PARTS: signer, authority, root, then the lists of the root and the authority
static void prepare(const Bytes parts[5], const AuthTime *today) {
    memset(&test, 0, sizeof test);
    test.store[0] = parts[1];
    test.root = test.local.root = parts[2];
    test.local.root_crl = parts[3];
    test.local.signing_crl = parts[4];
    test.today = *today;
}
static void drop(TlsChain *v) {
    while (v->count) CertFreeCertificateContext(v->certs[--v->count]);
}
// The error of a code signing chain, and what a policy makes of it
u32 test_code_chain(const Bytes parts[5], const AuthTime *at, const AuthTime *today, u32 flags,
                    u32 policy, u32 policy_flags, u32 *verdict) {
    prepare(parts, today);
    const WxeFileTime when = {at->date, at->clock};
    static TlsChain v;
    v = (TlsChain){.count = 1};
    v.certs[0] = CertCreateCertificateContext(1, parts[0].p, parts[0].n);
    u32 status = code_chain(&v, &when, 1, flags, 15000, 0);
    *verdict = chain_verdict(&v, status, policy, policy_flags);
    drop(&v);
    return status;
}
// The same for a caller that asks for a purpose the signer does not name.
u32 test_other_purpose(const Bytes parts[5], const AuthTime *today, u32 flags, u32 policy, u32 policy_flags,
                       u32 *errors) {
    static const char *const mail = "1.3.6.1.5.5.7.3.4";
    prepare(parts, today);
    TlsCert leaf = CertCreateCertificateContext(1, parts[0].p, parts[0].n);
    const TlsParameters params = {.size = sizeof params, .requested = {0, {1, &mail}}};
    const Chain *chain;
    if (!CertGetCertificateChain(0, leaf, NULL, 1, &params, flags, NULL, &chain)) return last_error;
    *errors = chain->errors;
    u32 result = chain_verdict(tls_find(chain, 0), tls_find(chain, 0)->validation, policy, policy_flags);
    CertFreeCertificateChain(chain);
    CertFreeCertificateContext(leaf);
    return result;
}
// What CERT_CHAIN_POLICY_SSL says about a server for which the common check
// has the answer SERVER. ERRORS are those of the chain.
u32 test_server(const Bytes parts[5], const Bytes uris[2], const AuthTime *today, int server, u32 flags,
                u32 policy_flags, const u16 *name, u32 *errors, u32 *downloads) {
    prepare(parts, today);
    for (u32 i = 0; i < 2; ++i) {
        test.uris[i] = uris[i];
        test.files[i] = parts[3 + i];
    }
    test.server = server;
    TlsCert leaf = CertCreateCertificateContext(1, parts[0].p, parts[0].n);
    const TlsParameters params = {.size = sizeof params};
    const Chain *chain;
    if (!CertGetCertificateChain(0, leaf, NULL, 1, &params, flags, NULL, &chain)) return last_error;
    const TlsPolicy ssl = {sizeof ssl, 2, 0, name};
    const Policy policy = {sizeof policy, policy_flags, &ssl};
    PolicyResult result = {.size = sizeof result};
    *errors = chain->errors;
    *downloads = test.downloads;
    if (!tls_policy(chain, &policy, &result)) result.error = last_error;
    CertFreeCertificateChain(chain);
    CertFreeCertificateContext(leaf);
    return result.error;
}
