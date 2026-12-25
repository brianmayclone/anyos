// SPDX-License-Identifier: MIT
// Outbound Win64 SSPI. Reuse the native TLS profile, certificates and
// entropy, moving records through SSPI buffers rather than a private socket.
#include "../../libhttps/https.c"
#include "server_check.h"
#include <stddef.h>

#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
typedef uint32_t U;
typedef uint8_t Byte;
typedef uint16_t Unit;
typedef struct { uintptr_t id, tag; } Handle;
typedef struct { U size, type; void *data; } Buffer;
typedef struct { U version, count; Buffer *buffers; } Buffers;
typedef struct { U alpn_count; void *alpn; U disabled, count; void *crypto; U flags; } Parameters;
typedef struct {
    U version, format, certs;
    void *list, *store;
    U mappers;
    void *mapper;
    U lifetime, flags, count;
    Parameters *settings;
} Credentials;
_Static_assert(sizeof(Credentials) == 72 && offsetof(Credentials, flags) == 52, "SCH_CREDENTIALS");
// The older SCHANNEL_CRED, version 4
typedef struct {
    U version, certs;
    void *list, *store;
    U mappers;
    void *mapper;
    U count;
    const U *algorithms;
    U protocols, weakest, strongest, lifetime, flags, format;
} OldCredentials;
_Static_assert(sizeof(OldCredentials) == 80 && offsetof(OldCredentials, flags) == 72, "SCHANNEL_CRED");
enum {
    NO_MEMORY = 0x80090300, BAD_HANDLE = 0x80090301, UNSUPPORTED = 0x80090302,
    INTERNAL = 0x80090304, NO_PACKAGE = 0x80090305, BAD_TOKEN = 0x80090308,
    ALTERED = 0x8009030f, SEQUENCE = 0x80090310, CONTINUE = 0x90312,
    EXPIRED = 0x90317, INCOMPLETE = 0x80090318, SHORT_BUFFER = 0x80090321,
    PRINCIPAL = 0x80090322, UNTRUSTED = 0x80090325, ILLEGAL = 0x80090326,
    CERT_UNKNOWN = 0x80090327, CERT_EXPIRED = 0x80090328, CERT_REVOKED = 0x80092010, MISMATCH = 0x80090331,
    DATA = 1, TOKEN = 2, MISSING = 4, EXTRA = 5, TRAILER = 6, HEADER = 7,
    ALLOCATE = 0x100, STREAM = 0x8000, MANUAL = 8, CRED = 0x53434352, CONTEXT = 0x53435458,
};
IMPORT U WxeRandomStrong(void *, U);
extern void *malloc(size_t);
extern void free(void *);
extern U wxe_tls_revoked(const Byte *chain, size_t size, U flags);
extern uintptr_t CertOpenStore(uintptr_t, U, uintptr_t, U, const void *);
extern int CertAddEncodedCertificateToStore(uintptr_t, U, const Byte *, U, U, const void **);
extern int CertCloseStore(uintptr_t, U);
static void wipe(void *p, size_t n) {
    volatile Byte *v = p;
    while (n--) *v++ = 0;
}
static U letter(const void *p, int wide, unsigned i) {
    return wide ? ((const Unit *)p)[i] : ((const Byte *)p)[i];
}
static int equal(const void *name, int wide, const char *s) {
    if (!name) return 0;
    for (U i = 0;; ++i) {
        U a = letter(name, wide, i), b = (Byte)s[i];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (b >= 'A' && b <= 'Z') b += 32;
        if (a != b) return 0;
        if (!b) return 1;
    }
}
#define UNISP "Microsoft Unified Security Protocol Provider"
static int package(const void *name, int wide) {
    return equal(name, wide, UNISP) || equal(name, wide, "Schannel");
}

// https.c asks this about the server before any key is agreed.
int https_check(const unsigned char *chain, size_t size, const char *name) {
    return wxe_check_server(chain, (U)size, name);
}
// The certificate number i as the server has sent it.
static const Byte *sent(const struct server *s, U i, U *size) {
    const Byte *at = s->chain;
    for (;; at += 4 + *size) {
        memcpy(size, at, 4);
        if (!i--) return at + 4;
    }
}

typedef struct {
    struct session tls;
    char host[256];
    const char *protocols[1];
    U flags, established, closing;
    uintptr_t store; // What the server has sent, for the chain
} Session;

static void discard(Session *s) {
    if (s->store) CertCloseStore(s->store, 0);
    wipe(s, sizeof *s);
    free(s);
}

// A caller-supplied SecHandle never becomes a pointer. A slot generation
// prevents stale handles from referring to a newly allocated credential.
typedef struct { uintptr_t id, tag; U flags, busy; Session *session; } Slot;
static Slot slots[128];
static uintptr_t serial;
static Byte lock;
static void enter(void) {
    while (__atomic_test_and_set(&lock, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void leave(void) { __atomic_clear(&lock, __ATOMIC_RELEASE); }
static U publish(Handle *h, U tag, U flags, Session *session) {
    if (!h) return BAD_HANDLE;
    enter();
    for (U i = 0; i < 128; ++i) {
        if (slots[i].tag) continue;
        uintptr_t id = (++serial << 7) | i;
        slots[i] = (Slot){id, tag, flags, 0, session};
        leave();
        *h = (Handle){id, tag};
        return 0;
    }
    leave();
    return NO_MEMORY;
}
static Slot *take(const Handle *h, U tag) {
    if (!h || h->tag != tag) return NULL;
    Slot *p = &slots[h->id & 127];
    enter();
    if (p->tag != tag || p->id != h->id || p->busy) p = NULL;
    else p->busy = 1;
    leave();
    return p;
}
static U done(Slot *p, U status) {
    enter();
    p->busy = 0;
    leave();
    return status;
}
static U release(Handle *h, U tag) {
    Slot *p = take(h, tag);
    if (!p) return BAD_HANDLE;
    if (p->session) discard(p->session);
    enter();
    memset(p, 0, sizeof *p);
    leave();
    return 0;
}
EXPORT U FreeCredentialsHandle(Handle *h) { return release(h, CRED); }
EXPORT U DeleteSecurityContext(Handle *h) { return release(h, CONTEXT); }

// Outbound only, without client certificates. Accept the flags for automatic
// or manual validation, revocation, strong crypto and no default credentials.
// The host name check can be left out only where the caller validates.
static int known_flags(U flags) {
    return !(flags & ~(flags & MANUAL ? 0x601fbcu : 0x601fb0u));
}
static U acquire_old(const OldCredentials *c, Handle *out, uint64_t *expiry) {
    if (c->certs || c->store || c->mappers || c->format || !known_flags(c->flags)) return UNSUPPORTED;
    // TLS 1.2 is the only version here. None named means the default.
    if ((c->protocols && !(c->protocols & 0x800)) || c->count || (c->weakest != UINT32_MAX && c->weakest > 128))
        return MISMATCH;
    if (expiry) *expiry = INT64_MAX;
    return publish(out, CRED, c->flags, NULL);
}
static U acquire(const void *name, U use, const Credentials *c, Handle *out, uint64_t *expiry, int wide) {
    if (!package(name, wide)) return NO_PACKAGE;
    if (use == 2 && c && c->version == 4) return acquire_old((const OldCredentials *)c, out, expiry);
    if (use != 2 || !c || c->version != 5 || c->certs || c->format || c->store ||
        c->mappers || c->count > 1 || !known_flags(c->flags)) return UNSUPPORTED;
    if (c->count) {
        const Parameters *params = c->settings;
        if (!params || params->alpn_count || params->count || params->flags || (params->disabled & 0x800))
            return UNSUPPORTED;
    }
    if (expiry) *expiry = INT64_MAX;
    return publish(out, CRED, c->flags, NULL);
}
#define ACQUIRE(suffix, wide) \
EXPORT U AcquireCredentialsHandle##suffix(void *principal, const void *name, U use, void *login, \
        const Credentials *auth, void *get_key, void *arg, Handle *out, uint64_t *expiry) { \
    if (principal || login || get_key || arg) return UNSUPPORTED; \
    return acquire(name, use, auth, out, expiry, wide); \
}
ACQUIRE(A, 0)
ACQUIRE(W, 1)

typedef struct Alloc Alloc;
struct Alloc { Alloc *next; };
static Alloc *allocated;
static void *owned(U n) {
    Alloc *p = malloc(sizeof *p + n);
    if (!p) return NULL;
    enter();
    p->next = allocated;
    allocated = p;
    leave();
    return p + 1;
}
EXPORT U FreeContextBuffer(void *buffer) {
    enter();
    for (Alloc **p = &allocated; *p; p = &(*p)->next) {
        Alloc *a = *p;
        if (buffer != a + 1) continue;
        *p = a->next;
        leave();
        free(a);
        return 0;
    }
    leave();
    return BAD_HANDLE;
}

static Buffer *find(Buffers *set, U type) {
    if (set && !set->version && set->buffers && set->count <= 32)
        for (U i = 0; i < set->count; ++i)
            if (set->buffers[i].type == type) return set->buffers + i;
    return NULL;
}
static U failure(const struct session *tls) {
    switch (https_tls_refused(tls)) {
    case 0: break;
    case SERVER_EXPIRED:
    case SERVER_TOO_NEW: return CERT_EXPIRED;
    case SERVER_OTHER_NAME: return PRINCIPAL;
    case SERVER_UNKNOWN_ISSUER:
    case SERVER_OWN_ISSUER: return UNTRUSTED;
    case SERVER_REVOKED: return CERT_REVOKED;
    default: return CERT_UNKNOWN;
    }
    const br_ssl_engine_context *eng = &tls->client.eng;
    switch (br_ssl_engine_last_error(eng)) {
    case BR_ERR_OK: return EXPIRED;
    case BR_ERR_X509_BAD_SERVER_NAME: return PRINCIPAL;
    case BR_ERR_X509_NOT_TRUSTED: return UNTRUSTED;
    case BR_ERR_X509_EXPIRED: return CERT_EXPIRED;
    case BR_ERR_BAD_MAC: return ALTERED;
    default: return ILLEGAL;
    }
}

// SSPI callers replay the input after INCOMPLETE. Never acknowledge
// a partial record to the TLS engine before the entire record is present.
static U receive(struct session *tls, Byte *src, U size, U *used) {
    br_ssl_engine_context *eng = &tls->client.eng;
    *used = 0;
    if (size < 5) return INCOMPLETE;
    U len = 5 + ((U)src[3] << 8) + src[4];
    if (len > 18437) return ILLEGAL;
    if (size < len) return INCOMPLETE;
    while (*used < len) {
        size_t n;
        Byte *b = br_ssl_engine_recvrec_buf(eng, &n);
        if (!b || !n) return ILLEGAL;
        if (n > len - *used) n = len - *used;
        memcpy(b, src + *used, n);
        br_ssl_engine_recvrec_ack(eng, n);
        *used += n;
        if (br_ssl_engine_current_state(eng) & BR_SSL_CLOSED) return failure(tls);
    }
    return 0;
}
static U emit(br_ssl_engine_context *eng, Buffer *out, U req) {
    U cap = out->size;
    out->size = 0;
    if (req & ALLOCATE) out->data = NULL;
    if (!(br_ssl_engine_current_state(eng) & BR_SSL_SENDREC)) return 0;
    if (req & ALLOCATE) {
        cap = 16384;
        out->data = owned(cap);
        if (!out->data) return NO_MEMORY;
    }
    while (br_ssl_engine_current_state(eng) & BR_SSL_SENDREC) {
        size_t n;
        Byte *b = br_ssl_engine_sendrec_buf(eng, &n);
        if (!b || !n || !out->data || n > cap - out->size) {
            if (req & ALLOCATE) { FreeContextBuffer(out->data); out->data = NULL; }
            return SHORT_BUFFER;
        }
        memcpy((Byte *)out->data + out->size, b, n);
        out->size += n;
        br_ssl_engine_sendrec_ack(eng, n);
    }
    return 0;
}
static U setup(Session *s, const void *target, int wide, Buffers *input) {
    if (!target || !letter(target, wide, 0)) return PRINCIPAL;
    for (U i = 0;; ++i) {
        U ch = letter(target, wide, i);
        if (i >= sizeof s->host || ch >= 127 || (ch && ch <= 32)) return PRINCIPAL;
        s->host[i] = ch;
        if (!ch) break;
    }
    Byte random[32];
    int ok = WxeRandomStrong(random, 32) == 32 &&
        https_tls_init(&s->tls, s->host, random, NULL, NULL, NULL);
    wipe(random, sizeof random);
    if (!ok) return INTERNAL;
    br_ssl_engine_context *eng = &s->tls.client.eng;
    s->tls.server.manual = !!(s->flags & MANUAL);
    Buffer *alpn = find(input, 18);
    if (alpn) {
        const Byte *b = alpn->data;
        if (!b || alpn->size < 10) return BAD_TOKEN;
        U size, kind;
        memcpy(&size, b, 4);
        memcpy(&kind, b + 4, 4);
        if (size > alpn->size - 4 || kind != 2 || size != 6u + b[8] + 256u * b[9]) return BAD_TOKEN;
        for (U i = 10; i < size + 4;) {
            U n = b[i++];
            if (!n || n > size + 4 - i) return BAD_TOKEN;
            if (n == 8 && !memcmp(b + i, "http/1.1", 8)) s->protocols[0] = "http/1.1";
            i += n;
        }
        if (!s->protocols[0]) return UNSUPPORTED;
        br_ssl_engine_set_protocol_names(eng, s->protocols, 1);
        if (!br_ssl_client_reset(&s->tls.client, s->host, 0)) return INTERNAL;
    }
    return 0;
}
static U advance(Session *s, Buffers *input, Buffer *out, U req) {
    br_ssl_engine_context *eng = &s->tls.client.eng;
    Buffer *in = find(input, TOKEN);
    if (in && in->size && !in->data) return BAD_TOKEN;
    U consumed = 0;
    while (in && consumed < in->size) {
        unsigned state = br_ssl_engine_current_state(eng);
        if (!(state & BR_SSL_RECVREC) || state & (BR_SSL_SENDAPP | BR_SSL_SENDREC)) break;
        U used, status = receive(&s->tls, (Byte *)in->data + consumed, in->size - consumed, &used);
        if (status == INCOMPLETE && consumed) break;
        if (status) return status;
        consumed += used;
    }
    if (in && consumed < in->size) {
        Buffer *extra = find(input, 0);
        if (!extra) return BAD_TOKEN;
        *extra = (Buffer){in->size - consumed, EXTRA, (Byte *)in->data + consumed};
    }
    U status = emit(eng, out, req);
    if (status || s->closing) return status;
    unsigned state = br_ssl_engine_current_state(eng);
    if (state & BR_SSL_CLOSED) return failure(&s->tls);
    if (!(state & BR_SSL_SENDAPP)) return CONTINUE;
    const struct server *p = &s->tls.server;
    status = p->manual ? 0 : wxe_tls_revoked(p->chain, p->used, s->flags);
    if (status) return status;
    s->established = 1;
    return 0;
}
static U initialize(const Handle *cred, const Handle *old, const void *target, U req,
                    Buffers *input, Handle *out, Buffers *output, U *attrs, uint64_t *expiry, int wide) {
    Buffer *token = find(output, TOKEN);
    if (!token) token = find(output, 0);
    if (!token || (!old && !out)) return BAD_TOKEN;
    // Only confidentiality, integrity, replay/sequence detection, supplied
    // credentials, extended errors, manual validation and token allocation.
    // This package always works on a stream.
    if (req & ~0x9c19cu) return UNSUPPORTED;
    req |= STREAM;
    if (!token->type) token->type = TOKEN;
    if (req & ALLOCATE) *token = (Buffer){0, TOKEN, NULL};
    if (attrs) *attrs = req;
    if (expiry) *expiry = INT64_MAX;
    if (old) {
        Slot *slot = take(old, CONTEXT);
        if (!slot) return BAD_HANDLE;
        if (out) *out = *old;
        return done(slot, advance(slot->session, input, token, req));
    }
    Slot *slot = take(cred, CRED);
    if (!slot) return BAD_HANDLE;
    U flags = slot->flags;
    done(slot, 0);
    Session *s = malloc(sizeof *s);
    if (!s) return NO_MEMORY;
    memset(s, 0, sizeof *s);
    s->flags = flags;
    U status = setup(s, target, wide, input);
    if (!status) status = advance(s, NULL, token, req);
    if (status == CONTINUE) {
        U result = publish(out, CONTEXT, 0, s);
        if (!result) return CONTINUE;
        if (req & ALLOCATE) {
            FreeContextBuffer(token->data);
            *token = (Buffer){0, TOKEN, NULL};
        }
        status = result;
    }
    discard(s);
    return status;
}
#define INIT(suffix, wide) \
EXPORT U InitializeSecurityContext##suffix(const Handle *cred, const Handle *old, const void *target, \
        U req, U reserved, U format, Buffers *input, U reserved2, Handle *out, Buffers *output, \
        U *attrs, uint64_t *expiry) { \
    return initialize(cred, old, target, req, input, out, output, attrs, expiry, wide); \
}
INIT(A, 0)
INIT(W, 1)

static int aes(br_ssl_engine_context *eng) {
    br_ssl_session_parameters sp;
    br_ssl_engine_get_session_parameters(eng, &sp);
    return sp.cipher_suite == BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 ||
           sp.cipher_suite == BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256;
}
static U query(Session *s, U attr, void *out) {
    br_ssl_engine_context *eng = &s->tls.client.eng;
    if (!out || !s->established) return BAD_HANDLE;
    switch (attr) {
    case 4: {
        U sizes[] = {aes(eng) ? 13 : 5, 16, 16384, 4, 1};
        memcpy(out, sizes, sizeof sizes);
        return 0;
    }
    case 0x53: {
        const struct server *p = &s->tls.server;
        U size;
        // The store with the other certificates lives as long as the session.
        const void *cert = NULL;
        if (!s->store) {
            s->store = CertOpenStore(2, 0, 0, 0, NULL);
            for (U i = 1; s->store && i < p->count; ++i) {
                const Byte *der = sent(p, i, &size);
                CertAddEncodedCertificateToStore(s->store, 1, der, size, 4, NULL);
            }
        }
        const Byte *leaf = sent(p, 0, &size);
        if (!s->store || !CertAddEncodedCertificateToStore(s->store, 1, leaf, size, 2, &cert))
            return INTERNAL;
        *(const void **)out = cert;
        return 0;
    }
    case 0x5a: { // SecPkgContext_ConnectionInfo: TLS 1.2 client, ECDHE
        U wide_key = !aes(eng);
        U facts[] = {0x800, wide_key ? 0 : 0x660e, wide_key ? 256 : 128, 0x800c, 256, 0xae06, 256};
        memcpy(out, facts, sizeof facts);
        return 0;
    }
    case 35: {
        memset(out, 0, 264);
        const char *name = br_ssl_engine_get_selected_protocol(eng);
        if (name) {
            ((U *)out)[0] = 1;
            ((U *)out)[1] = 2;
            ((Byte *)out)[8] = 8;
            memcpy((Byte *)out + 9, name, 8);
        }
        return 0;
    }
    default: return UNSUPPORTED;
    }
}
EXPORT U QueryContextAttributesA(const Handle *ctx, U attr, void *out) {
    Slot *p = take(ctx, CONTEXT);
    if (!p) return BAD_HANDLE;
    return done(p, query(p->session, attr, out));
}
EXPORT U QueryContextAttributesW(const Handle *ctx, U attr, void *out) {
    return QueryContextAttributesA(ctx, attr, out);
}
EXPORT U ApplyControlToken(const Handle *ctx, Buffers *msg) {
    Buffer *b = find(msg, TOKEN);
    // SCHANNEL_SHUTDOWN, or SCHANNEL_ALERT with a type and a number. Either
    // ends the connection here, always by the alert close_notify.
    if (!b || !b->data || !((b->size == 4 && *(U *)b->data == 1) || (b->size == 12 && *(U *)b->data == 2)))
        return UNSUPPORTED;
    Slot *p = take(ctx, CONTEXT);
    if (!p) return BAD_HANDLE;
    p->session->closing = 1;
    br_ssl_engine_close(&p->session->tls.client.eng);
    return done(p, 0);
}
static U encrypt(Session *s, Buffers *msg) {
    if (!s->established || s->closing) return SEQUENCE;
    br_ssl_engine_context *eng = &s->tls.client.eng;
    Buffer *h = find(msg, HEADER), *d = find(msg, DATA), *t = find(msg, TRAILER);
    if (!h || !d || !t || !d->size || !h->data || !d->data || !t->data) return BAD_TOKEN;
    U header = aes(eng) ? 13 : 5;
    size_t n;
    Byte *b = br_ssl_engine_sendapp_buf(eng, &n);
    if (!b || !n) return SEQUENCE;
    if (h->size < header || t->size < 16 || d->size > n) return SHORT_BUFFER;
    memcpy(b, d->data, d->size);
    br_ssl_engine_sendapp_ack(eng, d->size);
    br_ssl_engine_flush(eng, 0);
    b = br_ssl_engine_sendrec_buf(eng, &n);
    if (!b || n != header + d->size + 16) return INTERNAL;
    memcpy(h->data, b, h->size = header);
    memcpy(d->data, b + header, d->size);
    memcpy(t->data, b + header + d->size, t->size = 16);
    br_ssl_engine_sendrec_ack(eng, n);
    return 0;
}
EXPORT U EncryptMessage(const Handle *ctx, U qop, Buffers *msg, U sequence) {
    if (qop) return UNSUPPORTED;
    Slot *p = take(ctx, CONTEXT);
    if (!p) return BAD_HANDLE;
    return done(p, encrypt(p->session, msg));
}
static U decrypt(Session *s, Buffers *msg) {
    if (!s->established || s->closing) return SEQUENCE;
    br_ssl_engine_context *eng = &s->tls.client.eng;
    Buffer *d = find(msg, DATA);
    if (!d || d != msg->buffers || msg->count != 4 || !d->data) return BAD_TOKEN;
    U used, size = d->size;
    Byte *src = d->data;
    U header = aes(eng) ? 13 : 5;
    U status = receive(&s->tls, src, size, &used);
    if (status == INCOMPLETE) {
        U need = size < 5 ? 5 : 5 + ((U)src[3] << 8) + src[4];
        d[1] = (Buffer){need - size, MISSING, NULL};
    }
    if (status) return status;
    size_t n;
    Byte *b = br_ssl_engine_recvapp_buf(eng, &n);
    if (!b || n + header + 16 != used) return ILLEGAL;
    memcpy(src + header, b, n);
    br_ssl_engine_recvapp_ack(eng, n);
    d[0] = (Buffer){header, HEADER, src};
    d[1] = (Buffer){n, DATA, src + header};
    d[2] = (Buffer){16, TRAILER, src + header + n};
    d[3] = size > used ? (Buffer){size - used, EXTRA, src + used} : (Buffer){0};
    return 0;
}
EXPORT U DecryptMessage(const Handle *ctx, Buffers *msg, U sequence, U *qop) {
    Slot *p = take(ctx, CONTEXT);
    if (!p) return BAD_HANDLE;
    if (qop) *qop = 0;
    return done(p, decrypt(p->session, msg));
}

typedef struct {
    U flags;
    Unit version, rpc;
    U token;
    void *name, *comment;
    Unit text[sizeof UNISP];
} Package;
static U info(const void *name, void **out, int wide) {
    if (!out) return BAD_HANDLE;
    *out = NULL;
    if (!package(name, wide)) return NO_PACKAGE;
    Package *p = owned(sizeof *p);
    if (!p) return NO_MEMORY;
    *p = (Package){0x453, 1, 0xffff, 16384, p->text, p->text + sizeof UNISP - 1};
    if (wide) for (U i = 0; i < sizeof UNISP; ++i) p->text[i] = UNISP[i];
    else memcpy(p->text, UNISP, sizeof UNISP);
    *out = p;
    return 0;
}
typedef U (*operation)(void);
typedef U (*enumerate_fn)(U *, void **);
typedef U (*query_fn)(const void *, void **);
static U unsupported(void) { return UNSUPPORTED; }
struct function_table {
    uint32_t version;
    enumerate_fn list;
    operation query_credentials, acquire, release, reserved2;
    operation init, accept, complete, destroy, apply, query_context;
    operation impersonate, revert, sign, verify, free_buffer;
    query_fn query_package;
    operation reserved3, reserved4, export_context, import_context, add_credentials;
    operation reserved8, query_token, encrypt, decrypt, set_context, set_credentials;
    operation change_password, reserved9, query_context_ex, query_credentials_ex;
};
#define TABLE(suffix, wide, unisp) \
EXPORT U QuerySecurityPackageInfo##suffix(const void *name, void **out) { \
    return info(name, out, wide); \
} \
EXPORT U EnumerateSecurityPackages##suffix(U *count, void **out) { \
    if (!count) return BAD_HANDLE; \
    U status = info(unisp, out, wide); \
    *count = status ? 0 : 1; \
    return status; \
} \
EXPORT const struct function_table *InitSecurityInterface##suffix(void) { \
    static const struct function_table table = { \
        1, EnumerateSecurityPackages##suffix, unsupported, (operation)AcquireCredentialsHandle##suffix, \
        (operation)FreeCredentialsHandle, NULL, (operation)InitializeSecurityContext##suffix, \
        unsupported, unsupported, (operation)DeleteSecurityContext, (operation)ApplyControlToken, \
        (operation)QueryContextAttributes##suffix, unsupported, unsupported, unsupported, unsupported, \
        (operation)FreeContextBuffer, QuerySecurityPackageInfo##suffix, NULL, NULL, unsupported, \
        unsupported, unsupported, NULL, unsupported, (operation)EncryptMessage, (operation)DecryptMessage, \
        unsupported, unsupported, unsupported, NULL, unsupported, unsupported \
    }; \
    return &table; \
}
TABLE(A, 0, UNISP)
TABLE(W, 1, L"" UNISP)
