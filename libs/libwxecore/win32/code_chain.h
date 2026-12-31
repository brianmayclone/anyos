// SPDX-License-Identifier: MIT
// Chains of code signing and time stamping certificates. The only anchors
// are the two pinned Microsoft roots of authenticode.c. Everything else, be
// it from the caller, from the issuer's address in a certificate or from the
// local trust folder, is an untrusted candidate until its signature holds.
extern int wxe_code_certificate(Bytes, AuthCertificate *, int timestamp, int authority);
extern int wxe_code_root(Bytes, AuthCertificate *);
extern int wxe_code_issued(const AuthCertificate *child, const AuthCertificate *parent);
extern u32 wxe_code_crl(Bytes, AuthTime, const AuthCertificate *issuer, const AuthCertificate *subject);
enum { CODE_USAGE = 3, TIME_USAGE = 8, CHAIN_LIMIT = 6, REVOCATION_CACHE_ONLY = 0x80000000u };

// Whether the certificate names 1.3.6.1.5.5.7.3.`last` as a purpose.
static int chain_purpose(TlsCert c, u8 last) {
    static const u8 eku[] = {85, 29, 37}, prefix[] = {43, 6, 1, 5, 5, 7, 3};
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
            if (id.n == 8 && !memcmp(id.p, prefix, 7) && id.p[7] == last) return 1;
        }
    }
    return 0;
}

// The address of the issuer's certificate, or of the revocation list.
static Bytes chain_address(const AuthCertificate *cert, int list) {
    static const u8 access[] = {43, 6, 1, 5, 5, 7, 1, 1}, issuers[] = {43, 6, 1, 5, 5, 7, 48, 2};
    static const u8 points[] = {85, 29, 31};
    Bytes fields = cert->extensions, item, id, body, entries, entry, name, full, uri;
    while (fields.n) {
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id)) break;
        if (list ? !equals_oid(id, points, sizeof points) : !equals_oid(id, access, sizeof access)) continue;
        if ((item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) || !der(&item, 4, &body, NULL) ||
            !der(&body, 0x30, &entries, NULL)) break;
        while (entries.n && der(&entries, 0x30, &entry, NULL)) {
            if (list) {
                if (der(&entry, 0xa0, &name, NULL) && der(&name, 0xa0, &full, NULL) &&
                    der(&full, 0x86, &uri, NULL)) return uri;
            } else if (oid(&entry, &id) && equals_oid(id, issuers, sizeof issuers) && der(&entry, 0x86, &uri, NULL)) {
                return uri;
            }
        }
        break;
    }
    return (Bytes){0};
}

static int chain_same(Bytes a, Bytes b) { return a.n == b.n && !memcmp(a.p, b.p, a.n); }

static AuthTime chain_time(const WxeFileTime *at) {
    u16 t[8] = {0};
    if (!at || !FileTimeToSystemTime(at, t)) GetSystemTime(t);
    return (AuthTime){t[0] * 10000u + t[1] * 100u + t[3], t[4] * 10000u + t[5] * 100u + t[6]};
}

// Revocation is always checked against the present, whatever time the
// certificates are evaluated for.
static u32 chain_revocation(const AuthCertificate *issuer, const AuthCertificate *subject,
                            const AuthStore *local, u32 budget, int cached) {
    const Bytes lists[] = {local->root_crl, local->root2011_crl, local->signing_crl, local->signing2011_crl,
                           local->signing2024_crl[0], local->signing2024_crl[1], local->timestamp_crl,
                           local->timestamp2010_crl};
    AuthTime now = chain_time(NULL);
    for (u32 i = 0; i < sizeof lists / sizeof *lists; ++i) {
        u32 status = lists[i].n ? wxe_code_crl(lists[i], now, issuer, subject) : (u32)AUTH_OFFLINE;
        if (status != (u32)AUTH_OFFLINE) return status;
    }
    if (cached) return AUTH_OFFLINE;
    Bytes data = tls_download(chain_address(subject, 1), 8 * 1024 * 1024, budget);
    u32 status = data.n ? wxe_code_crl(data, now, issuer, subject) : (u32)AUTH_OFFLINE;
    free((void *)data.p);
    return status;
}

static int chain_add(TlsChain *v, Bytes data) {
    if (v->count == CHAIN_LIMIT || data.n > 65536) return 0;
    TlsCert c = CertCreateCertificateContext(1, data.p, data.n);
    if (!c) return 0;
    v->certs[v->count++] = c;
    return 1;
}

// One error stands for the whole chain. The end of a certificate comes before
// a missing list, but it never hides a revocation: callers may excuse it.
static u32 chain_dated(const TlsChain *v, u32 status) {
    return v->expired && (!status || status == (u32)AUTH_OFFLINE) ? 0x800b0101u : status;
}

// What the base, Authenticode and Microsoft root policies say about a chain
// with this error. The flags let only the failure pass that they name.
static u32 chain_verdict(const TlsChain *v, u32 status, u32 policy, u32 flags) {
    // CERT_CHAIN_POLICY_MICROSOFT_ROOT asks only where the chain ends. The
    // errors of the chain itself say that it is expired, that it serves another
    // purpose or that lists are missing. They count nothing here once all
    // signatures up to the root are right. Revoked stays revoked.
    if (policy == 7 && v->proven && status != (u32)AUTH_REVOKED) status = 0;
    if (status == (u32)AUTH_OFFLINE && (flags & 0xf00) == 0xf00) status = 0;
    if (status == 0x800b0101u && (flags & 1)) status = 0;
    if (status == 0x800b0109u && (flags & 0x10) && policy != 7) status = 0;
    if (!status && policy == 7 && v->root_kind != (flags & 0x20000u ? 2 : 1)) status = AUTH_UNTRUSTED_ROOT;
    return status;
}

// Extend v from its first certificate to a pinned root and verify all of it.
static u32 code_chain(TlsChain *v, const WxeFileTime *at, uintptr_t store, u32 flags, u32 budget, int timestamp) {
    u32 start = GetTickCount(), status = AUTH_BAD_CHAIN;
    AuthTime when = chain_time(at);
    AuthCertificate path[CHAIN_LIMIT];
    AuthStore local = {0};
    if (!(flags & 0x2004) && !(flags & REVOCATION_CACHE_ONLY)) wxe_refresh_trust();
    wxe_load_trust(&local);
    v->root_kind = 0;
    v->proven = 0;
    for (;;) {
        u32 i = v->count - 1;
        Bytes last = {v->certs[i]->encoded, v->certs[i]->size};
        if (!wxe_certificate_metadata(last, &path[i])) goto finish;
        if (chain_same(path[i].issuer, path[i].subject)) break;
        Bytes found = {0};
        const Bytes roots[] = {local.root, local.root2011};
        AuthCertificate other;
        for (u32 r = 0; r < 2 && !found.n; ++r)
            if (roots[r].n && wxe_certificate_metadata(roots[r], &other) && chain_same(other.subject, path[i].issuer))
                found = roots[r];
        if (found.n) {
            if (!chain_add(v, found)) goto finish;
            continue;
        }
        TlsCert c = NULL;
        int added = 0;
        while (store && (c = CertEnumCertificatesInStore(store, c))) {
            Bytes candidate = {c->encoded, c->size};
            if (wxe_code_certificate(candidate, &other, timestamp, 1) && wxe_certificate_metadata(last, &path[i]) &&
                chain_same(other.subject, path[i].issuer)) {
                added = chain_add(v, candidate);
                CertFreeCertificateContext(c);
                break;
            }
        }
        if (added) continue;
        u32 spent = GetTickCount() - start;
        // CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL and CERT_CHAIN_DISABLE_AIA
        if ((flags & 0x2004) || spent >= budget) goto finish;
        found = tls_download(chain_address(&path[i], 0), 65536, budget - spent);
        added = found.n && wxe_certificate_metadata(found, &other) && chain_same(other.subject, path[i].issuer) &&
                chain_add(v, found);
        free((void *)found.p);
        if (!added) goto finish;
    }
    u32 last = v->count - 1;
    status = AUTH_UNTRUSTED_ROOT;
    v->root_kind = wxe_code_root((Bytes){v->certs[last]->encoded, v->certs[last]->size}, &path[last]);
    if (!v->root_kind || !last) goto finish;
    for (u32 i = last; i--;) {
        status = AUTH_BAD_CHAIN;
        if (!wxe_code_certificate((Bytes){v->certs[i]->encoded, v->certs[i]->size}, &path[i], timestamp, i > 0)) {
            if (!i && !chain_purpose(v->certs[0], timestamp ? TIME_USAGE : CODE_USAGE)) status = 0x800b0110u;
            goto finish;
        }
        if (!wxe_code_issued(&path[i], &path[i + 1])) {
            status = 0x80096004u; // TRUST_E_CERT_SIGNATURE
            goto finish;
        }
    }
    status = 0;
    v->proven = 1;
    for (u32 i = 0; i <= last; ++i) {
        const AuthCertificate *c = &path[i];
        if (when.date < c->start.date || (when.date == c->start.date && when.clock < c->start.clock) ||
            when.date > c->end.date || (when.date == c->end.date && when.clock > c->end.clock)) {
            v->expired = 1;
        }
    }
    if (flags & 0x70000000u) {
        for (u32 i = last; i-- && status != (u32)AUTH_REVOKED;) {
            u32 spent = GetTickCount() - start;
            status = auth_both(status, spent < budget
                                           ? chain_revocation(&path[i + 1], &path[i], &local, budget - spent,
                                                              !!(flags & REVOCATION_CACHE_ONLY))
                                           : (u32)AUTH_OFFLINE);
        }
    }
    status = chain_dated(v, status);
finish:
    wxe_free_trust(&local);
    return status;
}
