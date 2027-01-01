// SPDX-License-Identifier: MIT
// TLS server chains. Supplied contexts are untrusted candidates.
// A chain for today is judged by the common check of anyOS (server_check.h).
// Only for another day, which that check does not know, the list of the build
// decides, without roots that have unsupported external name constraints.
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
    int central; // Judged by the common check
    int expired; // A date is wrong, whatever else VALIDATION says
    int proven; // Every signature up to a Microsoft root is right
    u32 root_kind; // Of a code signing chain: 1 or 2 for a Microsoft root
    struct TlsChain *next;
} TlsChain;
static TlsChain *tls_chains;
#include "tls_revocation.h"
#include "code_chain.h"
#include "server_check.h"
extern void __stdcall GetSystemTimeAsFileTime(WxeFileTime *);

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

// Ask the common check about the server with this name.
static u32 tls_ask(TlsChain *v, const char *host) {
    size_t size = 0;
    for (u32 i = 0; i < v->count; ++i) size += 4 + (size_t)v->certs[i]->size;
    u8 *chain = malloc(size), *at = chain;
    if (!chain) return 0x8007000eu;
    for (u32 i = 0; i < v->count; at += 4 + v->certs[i]->size, ++i) {
        memcpy(at, &v->certs[i]->size, 4);
        memcpy(at + 4, v->certs[i]->encoded, v->certs[i]->size);
    }
    int code = size <= UINT32_MAX ? wxe_check_server(chain, (u32)size, host) : SERVER_UNCHECKED;
    free(chain);
    switch (code) {
    case 0: return 0;
    case SERVER_EXPIRED:
    case SERVER_TOO_NEW: return 0x800b0101u;
    case SERVER_OTHER_NAME: return 0x800b010fu;
    case SERVER_UNKNOWN_ISSUER:
    case SERVER_OWN_ISSUER: return AUTH_UNTRUSTED_ROOT;
    case SERVER_REVOKED: return AUTH_REVOKED;
    default: return 0x800b010au;
    }
}
// The first server that a certificate names. A chain is built before the
// caller tells which server it wants, and the policy checks that one.
static void tls_own_name(TlsCert c, char out[254]) {
    static const u8 alternative[] = {85, 29, 17};
    AuthCertificate cert;
    out[0] = 0;
    if (!wxe_certificate_metadata((Bytes){c->encoded, c->size}, &cert)) return;
    Bytes fields = cert.extensions, item, id, text, list, name;
    while (fields.n) {
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id)) return;
        if (!equals_oid(id, alternative, sizeof alternative)) continue;
        if ((item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) || !der(&item, 4, &text, NULL) ||
            !der(&text, 0x30, &list, NULL)) return;
        while (list.n) {
            unsigned tag = *list.p;
            if (!der(&list, tag, &name, NULL)) return;
            if (tag != 0x82 || !name.n || name.n > 253) continue;
            for (u32 i = 0; i < name.n; ++i) out[i] = name.p[i] ? (char)name.p[i] : 1;
            if (out[0] == '*') out[0] = 'a'; // "*" stands for any label
            out[name.n] = 0;
            return;
        }
    }
}
static u32 tls_ask_today(TlsChain *v) {
    for (u32 i = 0; i < v->count; ++i)
        if (!tls_usage(v->certs[i])) return 0x800b0110u;
    char name[254];
    tls_own_name(v->certs[0], name);
    u32 status = tls_ask(v, name[0] ? name : "unnamed.invalid");
    return status == 0x800b010fu ? 0 : status;
}
// Callers often pass the time of a moment ago instead of none.
static int tls_today(const WxeFileTime *at) {
    if (!at) return 1;
    WxeFileTime clock;
    uint64_t now, then;
    GetSystemTimeAsFileTime(&clock);
    memcpy(&now, &clock, 8);
    memcpy(&then, at, 8);
    return (now > then ? now - then : then - now) < 6000000000u; // 10 minutes
}

// A published chain stays in the list until its last reference is gone.
static void tls_drop(TlsChain *v) {
    lock();
    int last = !--v->refs;
    TlsChain **slot = &tls_chains;
    while (last && *slot && *slot != v) slot = &(*slot)->next;
    if (last && *slot) *slot = v->next;
    unlock();
    if (!last) return;
    for (u32 i = 0; i < v->count; ++i) CertFreeCertificateContext(v->certs[i]);
    free(v);
}
static TlsChain *tls_find(const Chain *chain, int retain) {
    lock();
    TlsChain *v = tls_chains;
    while (v && &v->chain != chain) v = v->next;
    if (v && retain) ++v->refs;
    unlock();
    return v;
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

// Whether a certificate may serve the purpose with this dotted name. One
// without an extended key usage is not restricted.
static int tls_allows(TlsCert c, const char *name) {
    static const u8 eku[] = {85, 29, 37}, any[] = {85, 29, 37, 0};
    u8 want[64];
    u32 n = 0, arc = 0;
    for (uint64_t value = 0;; ++name) {
        if (*name >= '0' && *name <= '9') {
            value = value * 10 + (u32)(*name - '0');
            if (value > UINT32_MAX) return 0;
            continue;
        }
        if (*name && *name != '.') return 0;
        if (!arc++) want[0] = (u8)(value * 40);
        else {
            if (arc == 2) value += want[0];
            u32 shift = 28;
            while (shift && !(value >> shift)) shift -= 7;
            for (;; shift -= 7) {
                if (n == sizeof want) return 0;
                want[n++] = (u8)((value >> shift & 127) | (shift ? 128 : 0));
                if (!shift) break;
            }
        }
        value = 0;
        if (!*name) break;
    }
    AuthCertificate cert;
    if (!wxe_certificate_metadata((Bytes){c->encoded, c->size}, &cert)) return 0;
    Bytes fields = cert.extensions, item, id, body, list;
    while (fields.n) {
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id)) return 0;
        if (!equals_oid(id, eku, sizeof eku)) continue;
        if ((item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) || !der(&item, 4, &body, NULL) ||
            !der(&body, 0x30, &list, NULL)) return 0;
        while (list.n) {
            if (!oid(&list, &id)) return 0;
            if (equals_oid(id, want, n) || equals_oid(id, any, sizeof any)) return 1;
        }
        return 0;
    }
    return 1;
}
// The root is trusted as such, its extensions do not restrict the chain.
static int tls_named_usage(TlsChain *v, const TlsUsage *usage, u32 either) {
    for (u32 n = 0; n < usage->count; ++n) {
        int good = 1;
        for (u32 i = 0; i < v->count - !!v->root_kind; ++i) good &= tls_allows(v->certs[i], usage->oids[n]);
        if (good && either) return 1;
        if (!good && !either) return 0;
    }
    return !either;
}

int WIN(CertGetCertificateChain, 32)
CertGetCertificateChain(uintptr_t engine, TlsCert leaf, const WxeFileTime *at, uintptr_t store,
                        const TlsParameters *params, u32 flags, void *reserved, const Chain **out) {
    if (!out) return tls_error(87);
    *out = NULL;
    if (!leaf || !params || params->size < sizeof *params || reserved) return tls_error(87);
    // CACHE_END_CERT, CACHE_ONLY_URL_RETRIEVAL, DISABLE_AIA,
    // ACCUMULATIVE_TIMEOUT and CHECK_CHAIN_EXCLUDE_ROOT. Go programs pass
    // RETURN_LOWER_QUALITY_CONTEXTS: there is one chain, so lower_count is 0.
    // Any of the revocation scopes means the whole chain below its root.
    if (engine > 1 || (flags & ~(0x78002085u | REVOCATION_CACHE_ONLY))) return tls_error(50);
    u32 budget = 15000;
    if (params->size >= sizeof(TlsExtended)) {
        const TlsExtended *ext = (const TlsExtended *)params;
        if (ext->issuance.usage.count) return tls_error(50);
        if (ext->timeout && ext->timeout < budget) budget = ext->timeout;
    }
    const TlsUsage *usage = &params->requested.usage;
    // Purposes that a chain can be built for. All of the named ones must be
    // the same here, or any of them for USAGE_MATCH_TYPE_OR.
    int purpose = 0, named = 0;
    if (usage->count) {
        static const struct { const char *id; int last; } known[] = {
            {"1.3.6.1.5.5.7.3.1", 1}, {"1.3.6.1.5.5.7.3.3", CODE_USAGE}, {"1.3.6.1.5.5.7.3.8", TIME_USAGE}};
        if (!usage->oids || usage->count > 16 || params->requested.match > 1) return tls_error(50);
        for (u32 n = 0; n < usage->count; ++n) {
            if (!usage->oids[n]) return tls_error(87);
            int found = 0;
            for (u32 k = 0; k < 3; ++k) {
                u32 i = 0;
                while (known[k].id[i] && usage->oids[n][i] == known[k].id[i]) ++i;
                if (!known[k].id[i] && !usage->oids[n][i]) found = known[k].last;
            }
            // Any other purpose is compared with the certificates below.
            if (!found && !params->requested.match) { named = 1; continue; }
            if (found && !purpose) purpose = found;
            else if (!params->requested.match && found != purpose) return tls_error(50);
        }
        if (!purpose) named = 1;
    }
    if (purpose) {}
    else if (chain_purpose(leaf, 1)) purpose = 1;
    else if (chain_purpose(leaf, CODE_USAGE)) purpose = CODE_USAGE;
    else if (chain_purpose(leaf, TIME_USAGE)) purpose = TIME_USAGE;
    else purpose = 1;
    TlsChain *v = malloc(sizeof *v);
    if (!v) return tls_error(8);
    memset(v, 0, sizeof *v);
    v->refs = 1;
    if (!tls_date(v, at)) { tls_drop(v); return tls_error(87); }
    v->certs[0] = CertCreateCertificateContext(leaf->encoding, leaf->encoded, leaf->size);
    if (!v->certs[0]) { tls_drop(v); return tls_error(87); }
    v->count = 1;
    if (purpose != 1) {
        v->validation = code_chain(v, at, store, flags, budget, purpose == TIME_USAGE);
        goto built;
    }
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
    int anchored = tls_anchor(v);
    v->central = tls_today(at);
    u32 status = v->central ? tls_ask_today(v) : anchored ? tls_check(v, NULL) : AUTH_UNTRUSTED_ROOT;
    if (status == 0x800b0101u) {
        v->expired = 1;
        status = 0;
    }
    if (!status && (flags & 0x70000000u))
        status = flags & REVOCATION_CACHE_ONLY || !anchored ? (u32)AUTH_OFFLINE : tls_revocation(v, budget);
    v->validation = chain_dated(v, status);
built:
    // A caller that excuses a date or a missing list still gets no wrong purpose.
    if ((!v->validation || v->validation == 0x800b0101u || v->validation == (u32)AUTH_OFFLINE) && named && !tls_named_usage(v, usage, params->requested.match)) v->validation = 0x800b0110u;
    status = v->validation;
    u32 errors = !status ? 0 : status == (u32)AUTH_OFFLINE ? 0x01000040 : status == (u32)AUTH_REVOKED ? 4 :
                 status == 0x800b0101u ? 1 : status == 0x800b0110u ? 16 :
                 status == 0x800b0109u ? 32 : status == 0x80096004u ? 8 : 0x10000;
    if (v->expired) errors |= 1;
    for (u32 i = 0; i < v->count; ++i) {
        v->elements[i].size = sizeof(Element);
        v->elements[i].cert = v->certs[i];
        v->ordered[i] = &v->elements[i];
    }
    v->elements[0].errors = errors;
    if (v->root_kind) v->elements[v->count - 1].info = 8; // Self-signed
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

typedef const Chain *ChainPointer;
ChainPointer WIN(CertDuplicateCertificateChain, 4) CertDuplicateCertificateChain(const Chain *chain) {
    if (!chain || !tls_find(chain, 1)) {
        SetLastError(87);
        return NULL;
    }
    return chain;
}

// All chains use the one built-in engine.
void WIN(CertFreeCertificateChainEngine, 4) CertFreeCertificateChainEngine(void *engine) { (void)engine; }
void WIN(CertFreeCertificateChain, 4) CertFreeCertificateChain(const Chain *chain) {
    TlsChain *v = tls_find(chain, 0);
    if (v) tls_drop(v);
}

// The base, Authenticode and Microsoft root policies for a built chain.
static int chain_policy(TlsChain *v, u32 policy, u32 flags, PolicyResult *out) {
    u32 status = chain_verdict(v, v->validation, policy, flags);
    *out = (PolicyResult){out->size, status, status ? 0 : UINT32_MAX, status ? 0 : UINT32_MAX, NULL};
    tls_drop(v);
    return 1;
}

// RFC 6125: the DNS names and addresses of the leaf decide. Its common name
// counts only where it has none of them. "*" stands for the whole first label.
static int same_name(const u8 *p, u32 n, const char *host) {
    u32 at = 0;
    if (n > 2 && p[0] == '*' && p[1] == '.') {
        while (host[at] && host[at] != '.') ++at;
        if (!at || !host[at]) return 0;
        ++p, --n;
        // A wildcard directly below a top-level name covers nothing.
        u32 dots = 0;
        for (u32 i = 1; i < n; ++i) dots += p[i] == '.';
        if (!dots) return 0;
    }
    for (u32 i = 0; i < n; ++i, ++at) {
        u8 a = p[i], b = (u8)host[at];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (b >= 'A' && b <= 'Z') b += 32;
        if (!a || a != b) return 0;
    }
    return !host[at];
}
static int host_address(const char *host, u8 out[4]) {
    for (u32 i = 0; i < 4; ++i) {
        u32 value = 0, digits = 0;
        for (; *host >= '0' && *host <= '9' && digits < 4; ++host, ++digits) value = value * 10 + (u32)(*host - '0');
        if (!digits || digits > 3 || value > 255 || *host != (i == 3 ? 0 : '.')) return 0;
        out[i] = (u8)value;
        ++host;
    }
    return 1;
}
static int tls_names(TlsCert c, const char *host) {
    static const u8 alternative[] = {85, 29, 17}, common[] = {85, 4, 3};
    AuthCertificate cert;
    if (!wxe_certificate_metadata((Bytes){c->encoded, c->size}, &cert)) return 0;
    u8 address[4];
    int numeric = host_address(host, address), named = 0;
    Bytes fields = cert.extensions;
    while (fields.n) {
        Bytes item, id, text, list;
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id)) return 0;
        if (!equals_oid(id, alternative, sizeof alternative)) continue;
        if ((item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) ||
            !der(&item, 4, &text, NULL) || !der(&text, 0x30, &list, NULL) || text.n) return 0;
        while (list.n) {
            Bytes name;
            unsigned tag = *list.p;
            if (!der(&list, tag, &name, NULL)) return 0;
            if (tag == 0x82) {
                named = 1;
                if (!numeric && same_name(name.p, (u32)name.n, host)) return 1;
            } else if (tag == 0x87) {
                named = 1;
                if (numeric && name.n == 4 && !memcmp(name.p, address, 4)) return 1;
            }
        }
    }
    if (named || numeric) return 0;
    Bytes subject = cert.subject, names;
    if (!der(&subject, 0x30, &names, NULL)) return 0;
    int found = 0;
    while (names.n) {
        Bytes set, pair, id, value;
        if (!der(&names, 0x31, &set, NULL)) return 0;
        while (set.n) {
            if (!der(&set, 0x30, &pair, NULL) || !oid(&pair, &id) || !pair.n) return 0;
            unsigned tag = *pair.p;
            if (!der(&pair, tag, &value, NULL)) return 0;
            if (equals_oid(id, common, sizeof common))
                found = (tag == 12 || tag == 19 || tag == 22) && same_name(value.p, (u32)value.n, host);
        }
    }
    return found;
}

// CERT_CHAIN_POLICY_SSL for a client that judges a server. The flags of the
// policy and the checks of the SSL part let only the failure pass they name.
static int tls_policy(const Chain *chain, const Policy *params, PolicyResult *out) {
    const TlsPolicy *ssl = params->extra;
    u32 flags = params->flags;
    if (flags & ~0xffffu || (ssl && (ssl->size < sizeof *ssl || ssl->auth != 2 || ssl->checks & ~0x3380u)))
        return tls_error(50);
    if (ssl) {
        if (ssl->checks & 0x80) flags |= 0xf00;   // SECURITY_FLAG_IGNORE_REVOCATION
        if (ssl->checks & 0x100) flags |= 0x10;   // _UNKNOWN_CA
        if (ssl->checks & 0x200) flags |= 0x20;   // _WRONG_USAGE
        if (ssl->checks & 0x1000) flags |= 0x40;  // _CERT_CN_INVALID
        if (ssl->checks & 0x2000) flags |= 1;     // _CERT_DATE_INVALID
    }
    char host[256];
    unsigned n = 0;
    int named = ssl && ssl->name && *ssl->name && !(flags & 0x40);
    for (; named && ssl->name[n]; ++n) {
        unsigned ch = ssl->name[n];
        if (n >= sizeof host - 1) return tls_error(87);
        // What cannot be in a certificate's DNS name matches none.
        host[n] = ch > 32 && ch < 127 && ch != '*' ? (char)ch : 1;
    }
    if (n > 1 && host[n - 1] == '.') --n;
    host[n] = 0;
    TlsChain *v = tls_find(chain, 1);
    if (!v) return tls_error(6);
    u32 status = v->root_kind ? 0x800b0109u : v->validation;
    // The common check knows the server by its name, with what the user allowed.
    int asked = v->central && named && status != (u32)AUTH_OFFLINE && status != 0x800b0110u && status != (u32)AUTH_REVOKED;
    if (asked) status = tls_ask(v, host);
    if ((status == (u32)AUTH_OFFLINE && (flags & 0xf00) == 0xf00) || (status == 0x800b0101u && flags & 1) ||
        ((status == 0x800b0109u || status == 0x800b010au) && flags & 0x10) || (status == 0x800b0110u && flags & 0x20)) {
        status = 0;
        asked = 0;
    }
    if (!status && named && !asked && !tls_names(v->certs[0], host)) status = 0x800b010fu; // CERT_E_CN_NO_MATCH
    tls_drop(v);
    *out = (PolicyResult){out->size, status, status ? 0 : UINT32_MAX, status ? 0 : UINT32_MAX, NULL};
    return 1;
}
