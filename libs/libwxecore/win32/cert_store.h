// SPDX-License-Identifier: MIT
// Read-only enumeration of the native TLS anchors. A store context is
// metadata, never evidence of a valid chain or a successful signature.
static const Bytes root_certificates[] = {
#include "root_certificates.inc"
};
extern int wxe_certificate_time(Bytes *, AuthTime *);

static int root_metadata(Bytes bytes, AuthCertificate *cert) {
    Bytes outer, tbs, version, v, validity, extensions;
    cert->encoded = bytes;
    return der(&bytes, 0x30, &outer, NULL) && !bytes.n &&
           der(&outer, 0x30, &tbs, NULL) && der(&tbs, 0xa0, &version, NULL) &&
           der(&version, 2, &v, NULL) && v.n == 1 && *v.p == 2 &&
           serial_number(&tbs, &cert->serial) && der(&tbs, 0x30, &cert->algorithm, NULL) &&
           der(&tbs, 0x30, NULL, &cert->issuer) && der(&tbs, 0x30, &validity, NULL) &&
           wxe_certificate_time(&validity, &cert->start) &&
           wxe_certificate_time(&validity, &cert->end) && !validity.n &&
           der(&tbs, 0x30, NULL, &cert->subject) && der(&tbs, 0x30, &cert->public_key, NULL) &&
           der(&tbs, 0xa3, &extensions, NULL) && !tbs.n &&
           der(&extensions, 0x30, &cert->extensions, NULL) && !extensions.n;
}

uintptr_t WIN(CertOpenStore, 20)
CertOpenStore(uintptr_t provider, u32 encoding, uintptr_t crypt, u32 flags, const void *name) {
    (void)encoding;
    // CERT_STORE_PROV_SYSTEM_A/W, CURRENT_USER and LOCAL_MACHINE.
    u32 location = flags >> 16;
    if ((provider != 9 && provider != 10) || !name || crypt ||
        (location != 1 && location != 2) || (flags & 0xffff & ~0xc001u))
        return error(50);
    for (unsigned i = 0; i <= 4; ++i) {
        unsigned ch = provider == 10 ? ((const u16 *)name)[i] : ((const u8 *)name)[i];
        if (ch >= 'a' && ch <= 'z') ch -= 32;
        if (ch != (unsigned)"ROOT"[i]) return error(2);
    }
    Object *obj = malloc(sizeof *obj);
    if (!obj) return error(NO_MEMORY);
    obj->bytes = NULL;
    uintptr_t store;
    return publish(obj, &store, NULL) ? store : 0;
}

typedef struct RootContext {
    WxeCertContext value;
    struct RootContext *next;
    uintptr_t owner;
    u32 index, refs;
} RootContext;
static RootContext *root_contexts;

// Do not dereference an unrecognized pointer. Contexts own their DER and
// CERT_INFO allocations independently of the lifetime of the store handle.
static int context_ref(const WxeCertContext *value, int add, uintptr_t owner, u32 *index) {
    lock();
    RootContext **slot = &root_contexts;
    while (*slot && &(*slot)->value != value) slot = &(*slot)->next;
    RootContext *c = *slot;
    if (!c || (add && c->refs == UINT32_MAX)) {
        unlock();
        return error(BAD_ARGUMENT);
    }
    int match = !index || c->owner == owner;
    if (index) *index = c->index + 1;
    if (add) ++c->refs;
    else --c->refs;
    int remove = !c->refs;
    if (remove) *slot = c->next;
    unlock();
    if (remove) free(c);
    return match || error(BAD_ARGUMENT);
}

int WIN(CertFreeCertificateContext, 4) CertFreeCertificateContext(const WxeCertContext *value) {
    return !value || context_ref(value, 0, 0, NULL);
}

typedef const WxeCertContext *RootPointer;
RootPointer WIN(CertDuplicateCertificateContext, 4)
CertDuplicateCertificateContext(const WxeCertContext *value) {
    return value && context_ref(value, 1, 0, NULL) ? value : NULL;
}

RootPointer WIN(CertEnumCertificatesInStore, 8)
CertEnumCertificatesInStore(uintptr_t handle, const WxeCertContext *previous) {
    u32 index = 0;
    if (previous && !context_ref(previous, 0, handle, &index)) return NULL;
    Object *store = acquire(handle, 1, 0);
    if (!store) {
        error(INVALID_HANDLE);
        return NULL;
    }
    int roots = store->roots;
    drop(store);
    if (!roots || index >= sizeof root_certificates / sizeof root_certificates[0]) {
        error(roots ? 0x80092004u : 50); // CRYPT_E_NOT_FOUND
        return NULL;
    }
    AuthCertificate cert;
    Buffer b = {NULL, 0};
    if (!root_metadata(root_certificates[index], &cert) || !put_certificate(&b, NULL, &cert)) {
        error(BAD_MSG);
        return NULL;
    }
    RootContext *c = malloc(sizeof *c + b.used);
    if (!c) {
        error(NO_MEMORY);
        return NULL;
    }
    __builtin_memset(c + 1, 0, b.used);
    b = (Buffer){(u8 *)(c + 1), 0};
    if (!put_certificate(&b, &c->value, &cert)) {
        free(c);
        error(BAD_MSG);
        return NULL;
    }
    c->value.store = (const void *)handle;
    c->owner = handle;
    c->index = index;
    c->refs = 1;
    lock();
    c->next = root_contexts;
    root_contexts = c;
    unlock();
    return &c->value;
}
