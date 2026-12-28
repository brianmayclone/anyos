// SPDX-License-Identifier: MIT
// Direct, signed distribution points on an already authenticated issuer
// path only. Unavailable, stale, indirect or unmatched CRLs fail closed.
extern Bytes wxe_tls_root(u32);
extern int wxe_certificate_metadata(Bytes, AuthCertificate *);
extern u32 wxe_tls_crl(Bytes, AuthTime, const AuthCertificate *, const AuthCertificate *, Bytes, int);
extern uintptr_t __stdcall InternetOpenW(const u16 *, u32, const u16 *, const u16 *, u32);
extern uintptr_t __stdcall InternetOpenUrlW(uintptr_t, const u16 *, const u16 *, u32, u32, uintptr_t);
extern int __stdcall InternetReadFile(uintptr_t, void *, u32, u32 *);
extern int __stdcall InternetCloseHandle(uintptr_t);
extern int __stdcall WinHttpSetTimeouts(uintptr_t, int, int, int, int);
extern int wxe_http_limit(uintptr_t, uint32_t);
extern int __stdcall WinHttpQueryHeaders(uintptr_t, u32, const u16 *, void *, u32 *, u32 *);

static int tls_details(AuthCertificate *c, Bytes *uri) {
    Bytes fields = c->extensions;
    int crl_sign = 0;
    c->key_id = (Bytes){0};
    while (fields.n) {
        Bytes item, id, body;
        if (!der(&fields, 0x30, &item, NULL) || !oid(&item, &id) ||
            (item.n && *item.p == 1 && !der(&item, 1, NULL, NULL)) ||
            !der(&item, 4, &body, NULL) || item.n) return 0;
        if (id.n != 3 || id.p[0] != 85 || id.p[1] != 29) continue;
        if (id.p[2] == 14) {
            if (c->key_id.n || !der(&body, 4, &c->key_id, NULL) || body.n) return 0;
        } else if (id.p[2] == 15) {
            Bytes bits;
            if (!der(&body, 3, &bits, NULL) || bits.n < 2 || body.n) return 0;
            crl_sign = !!(bits.p[1] & 2);
        } else if (uri && id.p[2] == 31) {
            Bytes points, point, name, full;
            if (uri->n || !der(&body, 0x30, &points, NULL) || body.n ||
                !der(&points, 0x30, &point, NULL) || points.n ||
                !der(&point, 0xa0, &name, NULL) || point.n ||
                !der(&name, 0xa0, &full, NULL) || name.n ||
                !der(&full, 0x86, uri, NULL) || full.n) return 0;
        }
    }
    return uri ? uri->n != 0 : crl_sign && c->key_id.n;
}

// Fetch a public file over plain HTTP. Its content is untrusted.
static Bytes tls_download(Bytes uri, u32 limit, u32 budget) {
    const Bytes none = {0};
    if (!budget || uri.n <= 8 || uri.n > 512 || memcmp(uri.p, "http://", 7)) return none;
    u16 url[513];
    for (u32 i = 0; i < uri.n; ++i) {
        u8 c = uri.p[i];
        if (i >= 7 && !((c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') ||
            (c >= 'A' && c <= 'Z') || c == '/' || c == '.' || c == '-' || c == '_' || c == '%' || c == '(' || c == ')'))
            return none;
        url[i] = c;
    }
    url[uri.n] = 0;
    uintptr_t session = InternetOpenW(L"anyOS certificate service", 1, NULL, NULL, 0);
    if (!session) return none;
    uintptr_t request = 0;
    if (WinHttpSetTimeouts(session, budget, budget, budget, budget) && wxe_http_limit(session, budget))
        request = InternetOpenUrlW(session, url, NULL, 0, 0, 0);
    InternetCloseHandle(session);
    if (!request) return none;
    u32 code = 0, size = 4;
    Bytes result = none;
    if (WinHttpQueryHeaders(request, 0x20000013, NULL, &code, &size, NULL) && code == 200) {
        u8 *data = malloc(limit);
        u32 used = 0, n;
        while (data && used < limit && InternetReadFile(request, data + used, limit - used, &n)) {
            if (!n) {
                result = (Bytes){data, used};
                break;
            }
            used += n;
        }
        if (!result.n) {
            free(data);
            result = none;
        }
    }
    InternetCloseHandle(request);
    return result;
}

static u32 tls_fetch_crl(Bytes uri, AuthTime now, const AuthCertificate *issuer,
                         const AuthCertificate *subject, int ca, u32 budget) {
    Bytes data = tls_download(uri, 2 * 1024 * 1024, budget);
    u32 status = data.n ? wxe_tls_crl(data, now, issuer, subject, uri, ca) : (u32)AUTH_OFFLINE;
    free((void *)data.p);
    return status;
}

static u32 tls_revocation(TlsChain *v, u32 budget) {
    u32 start = GetTickCount();
    AuthCertificate issuer, subject;
    u16 t[8];
    GetSystemTime(t);
    AuthTime now = {t[0] * 10000u + t[1] * 100u + t[3], t[4] * 10000u + t[5] * 100u + t[6]};
    if (!wxe_certificate_metadata(wxe_tls_root(v->anchor), &issuer)) return AUTH_OFFLINE;
    u32 status = 0;
    for (u32 i = v->count; i > 0 && status != (u32)AUTH_REVOKED; --i) {
        TlsCert cert = v->certs[i-1];
        Bytes uri = {0};
        if (!wxe_certificate_metadata((Bytes){cert->encoded, cert->size}, &subject)) return AUTH_OFFLINE;
        u32 elapsed = GetTickCount() - start, found = AUTH_OFFLINE;
        if (tls_details(&subject, &uri) && tls_details(&issuer, NULL) && subject.issuer.n == issuer.subject.n &&
            !memcmp(subject.issuer.p, issuer.subject.p, subject.issuer.n) && elapsed < budget)
            found = tls_fetch_crl(uri, now, &issuer, &subject, i > 1, budget - elapsed);
        status = auth_both(status, found);
        issuer = subject;
    }
    return auth_both(status, GetTickCount() - start > budget ? (u32)AUTH_OFFLINE : 0);
}
