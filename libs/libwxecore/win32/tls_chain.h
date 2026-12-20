// SPDX-License-Identifier: MIT
// TLS server chains only. Supplied contexts are untrusted candidates.
// The sole trust source is the native HTTPS anchor table, including its
// exclusion of roots with unsupported external name constraints.
size_t wxe_verify_strlen(const char *text) {
    size_t n = 0;
    while (text[n]) ++n;
    return n;
}

static const br_x509_trust_anchor tls_anchors[] = {
#include "anchors.inc"
};
typedef const WxeCertContext *TlsCert;
extern TlsCert __stdcall CertCreateCertificateContext(u32, const u8 *, u32);
extern TlsCert __stdcall CertEnumCertificatesInStore(uintptr_t, TlsCert);
extern int __stdcall CertFreeCertificateContext(TlsCert);
extern int __stdcall FileTimeToSystemTime(const WxeFileTime *, u16 *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

typedef struct { u32 count; const char *const *oids; } TlsUsage;
typedef struct { u32 match; TlsUsage usage; } TlsMatch;
typedef struct { u32 size; TlsMatch requested; } TlsParameters;
typedef struct { TlsParameters base; TlsMatch issuance; u32 timeout; } TlsExtended;
typedef struct { u32 size, auth, checks; const u16 *name; } TlsPolicy;
typedef struct TlsChain {
    Chain chain;
    Simple simple;
    const Simple *list[1];
    Element elements[16];
    const Element *ordered[16];
    TlsCert certs[16];
    u32 count, refs, days, seconds, anchor, validation;
    struct TlsChain *next;
} TlsChain;
static TlsChain *tls_chains;
#include "tls_revocation.h"

// Select the issuer from the fixed anchor table. BearSSL still verifies
// the signature and the complete server path against that anchor.
static int tls_anchor(TlsChain *v) {
    TlsCert last = v->certs[v->count - 1];
    AuthCertificate cert;
    if (!wxe_certificate_metadata((Bytes){last->encoded, last->size}, &cert)) return 0;
    for (u32 i = 0; i < sizeof tls_anchors / sizeof *tls_anchors; ++i) {
        const br_x500_name *dn = &tls_anchors[i].dn;
        if (cert.issuer.n != dn->len || memcmp(cert.issuer.p, dn->data, dn->len)) continue;
        Bytes root = wxe_tls_root(i);
        if (!root.n) return 0;
        if (last->size == root.n && !memcmp(last->encoded, root.p, root.n)) {
            if (v->count == 1) return 0;
            CertFreeCertificateContext(last);
            --v->count;
        }
        v->anchor = i;
        return 1;
    }
    return 0;
}

// The minimal verifier checks issuer signatures, validity, key strength,
// DNS identity and CA constraints. Enforce serverAuth EKU separately.
static int tls_usage(TlsCert c) {
    static const u8 eku[] = {85, 29, 37};
    static const u8 server[] = {43, 6, 1, 5, 5, 7, 3, 1};
    Bytes outer, tbs, ext, fields, data = {c->encoded, c->size};
    if (!der(&data, 0x30, &outer, NULL) || !der(&outer, 0x30, &tbs, NULL)) return 0;
    while (tbs.n && tbs.p[0] != 0xa3)
        if (!der(&tbs, tbs.p[0], NULL, NULL)) return 0;
    if (!der(&tbs, 0xa3, &ext, NULL) || !der(&ext, 0x30, &fields, NULL)) return 0;
    int seen = 0;
    while (fields.n) {
        Bytes item, id, list;
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id)) return 0;
        if (!equals_oid(id, eku, sizeof eku)) continue;
        if (seen++ || (item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) ||
            !der(&item, 4, &ext, NULL) || !der(&ext, 0x30, &list, NULL) || ext.n) return 0;
        int found = 0;
        while (list.n) {
            if (!oid(&list, &id)) return 0;
            found |= equals_oid(id, server, sizeof server);
        }
        if (!found) return 0;
    }
    return 1;
}

static u32 tls_check(TlsChain *v, const char *host) {
    br_x509_minimal_context *ctx = malloc(sizeof *ctx);
    if (!ctx) return 0x8007000eu;
    br_x509_minimal_init(ctx, &br_sha256_vtable, tls_anchors + v->anchor, 1);
    br_x509_minimal_set_hash(ctx, br_sha256_ID, &br_sha256_vtable);
    br_x509_minimal_set_hash(ctx, br_sha384_ID, &br_sha384_vtable);
    br_x509_minimal_set_hash(ctx, br_sha512_ID, &br_sha512_vtable);
    br_x509_minimal_set_rsa(ctx, &br_rsa_i31_pkcs1_vrfy);
    br_x509_minimal_set_ecdsa(ctx, &br_ec_prime_i31, &br_ecdsa_i31_vrfy_asn1);
    br_x509_minimal_set_time(ctx, v->days, v->seconds);
    br_x509_minimal_set_minrsa(ctx, 256);
    const br_x509_class **x = &ctx->vtable;
    (*x)->start_chain(x, host);
    for (u32 i = 0; i < v->count; ++i) {
        TlsCert c = v->certs[i];
        if (!tls_usage(c)) {
            free(ctx);
            return 0x800b0110u;
        }
        (*x)->start_cert(x, c->size);
        (*x)->append(x, c->encoded, c->size);
        (*x)->end_cert(x);
    }
    unsigned status = (*x)->end_chain(x);
    free(ctx);
    switch (status) {
    case 0: return 0;
    case BR_ERR_X509_BAD_SERVER_NAME: return 0x800b010fu;
    case BR_ERR_X509_EXPIRED: return 0x800b0101u;
    case BR_ERR_X509_NOT_TRUSTED: return 0x800b0109u;
    default: return 0x800b010au;
    }
}

static void tls_drop(TlsChain *v) {
    if (__atomic_sub_fetch(&v->refs, 1, __ATOMIC_ACQ_REL)) return;
    for (u32 i = 0; i < v->count; ++i) CertFreeCertificateContext(v->certs[i]);
    free(v);
}
static int tls_error(u32 code) {
    SetLastError(code);
    return 0;
}
static int tls_date(TlsChain *v, const WxeFileTime *at) {
    u16 t[8] = {0};
    if (at) {
        if (!FileTimeToSystemTime(at, t)) return 0;
    } else GetSystemTime(t);
    if (t[0] < 1970 || t[0] > 9999 || !t[1] || t[1] > 12 || !t[3]) return 0;
    static const u32 starts[] = {0,31,59,90,120,151,181,212,243,273,304,334};
    u32 y = t[0], n = y - 1;
    v->days = 366 + n * 365 + n / 4 - n / 100 + n / 400 + starts[t[1]-1] + t[3] - 1;
    if (t[1] > 2 && !(y % 4) && ((y % 100) || !(y % 400))) ++v->days;
    v->seconds = t[4] * 3600 + t[5] * 60 + t[6];
    return 1;
}

int WIN(CertGetCertificateChain, 32)
CertGetCertificateChain(uintptr_t engine, TlsCert leaf, const WxeFileTime *at, uintptr_t store,
                        const TlsParameters *params, u32 flags, void *reserved, const Chain **out) {
    if (!out) return tls_error(87);
    *out = NULL;
    if (!leaf || !params || params->size < sizeof *params || reserved) return tls_error(87);
    // CACHE_END_CERT, CACHE_ONLY_URL_RETRIEVAL, DISABLE_AIA,
    // ACCUMULATIVE_TIMEOUT and CHECK_CHAIN_EXCLUDE_ROOT.
    if (engine > 1 || (flags & ~0x48002005u)) return tls_error(50);
    u32 budget = 15000;
    if (params->size >= sizeof(TlsExtended)) {
        const TlsExtended *ext = (const TlsExtended *)params;
        if (ext->issuance.usage.count) return tls_error(50);
        if (ext->timeout && ext->timeout < budget) budget = ext->timeout;
    }
    const TlsUsage *usage = &params->requested.usage;
    if (usage->count) {
        static const char server[] = "1.3.6.1.5.5.7.3.1";
        if (!usage->oids || usage->count > 16 || params->requested.match > 1) return tls_error(50);
        int server_auth = 0;
        for (u32 n = 0; n < usage->count; ++n) {
            if (!usage->oids[n]) return tls_error(87);
            u32 i = 0;
            while (i < sizeof server && usage->oids[n][i] == server[i]) ++i;
            if (i == sizeof server) server_auth = 1;
            else if (!params->requested.match) return tls_error(50);
        }
        if (!server_auth) return tls_error(50);
    }
    TlsChain *v = malloc(sizeof *v);
    if (!v) return tls_error(8);
    memset(v, 0, sizeof *v);
    v->refs = 1;
    if (!tls_date(v, at)) { tls_drop(v); return tls_error(87); }
    v->certs[0] = CertCreateCertificateContext(leaf->encoding, leaf->encoded, leaf->size);
    if (!v->certs[0]) { tls_drop(v); return tls_error(87); }
    v->count = 1;
    // Accept a server-supplied sequence in issuer order, omitting a
    // repeated leaf. No certificate in this store can grant trust.
    if (store) {
        TlsCert c = NULL;
        while ((c = CertEnumCertificatesInStore(store, c))) {
            if (c->size == leaf->size && !memcmp(c->encoded, leaf->encoded, c->size)) continue;
            if (v->count == 16) {
                CertFreeCertificateContext(c);
                tls_drop(v);
                return tls_error(50);
            }
            TlsCert copy = CertCreateCertificateContext(c->encoding, c->encoded, c->size);
            if (!copy) {
                CertFreeCertificateContext(c);
                tls_drop(v);
                return tls_error(8);
            }
            v->certs[v->count++] = copy;
        }
        u32 error = GetLastError();
        if (error != 0x80092004u) { tls_drop(v); return tls_error(error); }
    }
    u32 status = tls_anchor(v) ? tls_check(v, NULL) : AUTH_UNTRUSTED_ROOT;
    if (!status && (flags & 0x40000000u)) status = tls_revocation(v, budget);
    v->validation = status;
    u32 errors = !status ? 0 : status == (u32)AUTH_OFFLINE ? 0x01000040 : status == (u32)AUTH_REVOKED ? 4 :
                 status == 0x800b0101u ? 1 : status == 0x800b0110u ? 16 :
                 status == 0x800b0109u ? 32 : 0x10000;
    for (u32 i = 0; i < v->count; ++i) {
        v->elements[i].size = sizeof(Element);
        v->elements[i].cert = v->certs[i];
        v->ordered[i] = &v->elements[i];
    }
    v->elements[0].errors = errors;
    v->simple.size = sizeof(Simple);
    v->simple.errors = errors;
    v->simple.count = v->count;
    v->simple.elements = v->ordered;
    v->list[0] = &v->simple;
    v->chain.size = sizeof(Chain);
    v->chain.errors = errors;
    v->chain.count = 1;
    v->chain.chains = v->list;
    lock();
    v->next = tls_chains;
    tls_chains = v;
    unlock();
    *out = &v->chain;
    return 1;
}

void WIN(CertFreeCertificateChain, 4) CertFreeCertificateChain(const Chain *chain) {
    lock();
    TlsChain **slot = &tls_chains;
    while (*slot && &(*slot)->chain != chain) slot = &(*slot)->next;
    TlsChain *v = *slot;
    if (v) *slot = v->next;
    unlock();
    if (v) tls_drop(v);
}

static int tls_policy(const Chain *chain, const Policy *params, PolicyResult *out) {
    const TlsPolicy *ssl = params->extra;
    if (params->flags || !ssl || ssl->size != sizeof *ssl || ssl->auth != 2 || ssl->checks ||
        !ssl->name || !*ssl->name) return tls_error(50);
    char host[255];
    unsigned n = 0;
    for (; ssl->name[n]; ++n) {
        unsigned ch = ssl->name[n];
        if (n >= sizeof host - 1 || !((ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z') ||
            (ch >= '0' && ch <= '9') || ch == '-' || ch == '.')) return tls_error(87);
        host[n] = ch;
    }
    host[n] = 0;
    lock();
    TlsChain *v = tls_chains;
    while (v && &v->chain != chain) v = v->next;
    if (v) __atomic_add_fetch(&v->refs, 1, __ATOMIC_RELAXED);
    unlock();
    if (!v) return tls_error(6);
    u32 result = v->validation ? v->validation : tls_check(v, host);
    tls_drop(v);
    *out = (PolicyResult){sizeof *out, result, result ? 0 : UINT32_MAX, result ? 0 : UINT32_MAX, NULL};
    return 1;
}
