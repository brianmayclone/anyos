// SPDX-License-Identifier: MIT
// Read-only enumeration of the native TLS anchors. A store context is
// metadata, never evidence of a valid chain or a successful signature.
static const Bytes root_certificates[] = {
#include "root_certificates.inc"
};
extern int wxe_certificate_time(Bytes *, AuthTime *);
#include "cert_named_store.h"

static int certificate_metadata(Bytes bytes, AuthCertificate *cert) {
    Bytes outer, tbs, version, v, validity, extensions, signature;
    cert->encoded = bytes;
    return der(&bytes, 0x30, &outer, NULL) && !bytes.n &&
           der(&outer, 0x30, &tbs, NULL) && algorithm(&outer, NULL) &&
           der(&outer, 3, &signature, NULL) && signature.n >= 2 && !*signature.p && !outer.n &&
           der(&tbs, 0xa0, &version, NULL) &&
           der(&version, 2, &v, NULL) && v.n == 1 && *v.p == 2 &&
           serial_number(&tbs, &cert->serial) && algorithm(&tbs, &cert->algorithm) &&
           der(&tbs, 0x30, NULL, &cert->issuer) && der(&tbs, 0x30, &validity, NULL) &&
           wxe_certificate_time(&validity, &cert->start) &&
           wxe_certificate_time(&validity, &cert->end) && !validity.n &&
           der(&tbs, 0x30, NULL, &cert->subject) && der(&tbs, 0x30, &cert->public_key, NULL) &&
           der(&tbs, 0xa3, &extensions, NULL) && !tbs.n &&
           der(&extensions, 0x30, &cert->extensions, NULL) && !extensions.n;
}

static uintptr_t open_store(uintptr_t provider, uintptr_t crypt, u32 flags, const void *name) {
    if (provider == 2) { // CERT_STORE_PROV_MEMORY
        // CREATE_NEW, NO_CRYPT_RELEASE, ENUM_ARCHIVED (this store hides none)
        // and DEFER_CLOSE_UNTIL_LAST_FREE.
        if (crypt || name || (flags & ~0x2205u)) return error(50);
        Object *obj = malloc(sizeof *obj);
        if (!obj) return error(NO_MEMORY);
        obj->bytes = NULL;
        uintptr_t handle;
        return publish(obj, &handle, NULL, 2) ? handle : 0;
    }
    // CERT_STORE_PROV_SYSTEM_A/W, CURRENT_USER and LOCAL_MACHINE. The other
    // stores of Windows exist but hold nothing. Programs can add their own.
    u32 location = flags >> 16;
    if ((provider != 9 && provider != 10) || !name || crypt ||
        (location != 1 && location != 2) || (flags & 0xffff & ~0xf205u))
        return error(50);
    static const char *const stores[] = {"ROOT", "AUTHROOT", "MY", "CA", "TRUST", "DISALLOWED",
                                         "TRUSTEDPUBLISHER", "TRUSTEDPEOPLE", "ADDRESSBOOK"};
    u32 which = 0;
    for (; which < sizeof stores / sizeof *stores; ++which) {
        unsigned i = 0, ch;
        do {
            ch = provider == 10 ? ((const u16 *)name)[i] : ((const u8 *)name)[i];
            if (ch >= 'a' && ch <= 'z') ch -= 32;
        } while (ch == (u8)stores[which][i] && stores[which][i++]);
        if (!ch && !stores[which][i ? i - 1 : 0]) break;
    }
    if (which == sizeof stores / sizeof *stores) return open_named(name, provider == 10, location, flags);
    Object *obj = malloc(sizeof *obj);
    if (!obj) return error(NO_MEMORY);
    obj->bytes = NULL;
    uintptr_t store;
    return publish(obj, &store, NULL, which < 2 ? 10 : 11) ? store : 0;
}

uintptr_t WIN(CertOpenStore, 20)
CertOpenStore(uintptr_t provider, u32 encoding, uintptr_t crypt, u32 flags, const void *name) {
    (void)encoding;
    uintptr_t handle = open_store(provider, crypt, flags, name);
    Object *obj = flags & 4 ? acquire(handle, 1, 0) : NULL;
    if (obj) {
        obj->deferred = 1;
        drop(obj);
    }
    return handle;
}

typedef struct StoreContext {
    WxeCertContext value;
    struct StoreContext *next;
    uintptr_t owner;
    u32 index, refs, holds; // holds: keeps a deferred store open
} StoreContext;
static StoreContext *contexts;

// Do not dereference an unrecognized pointer. Contexts own their DER and
// CERT_INFO allocations independently of the lifetime of the store handle.
static int context_ref(const WxeCertContext *value, int add, uintptr_t owner, u32 *index) {
    lock();
    StoreContext **slot = &contexts;
    while (*slot && &(*slot)->value != value) slot = &(*slot)->next;
    StoreContext *c = *slot;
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
    if (remove) {
        if (c->holds) CertCloseStore(c->owner, 0);
        free(c);
    }
    return match || error(BAD_ARGUMENT);
}

int WIN(CertFreeCertificateContext, 4) CertFreeCertificateContext(const WxeCertContext *value) {
    return !value || context_ref(value, 0, 0, NULL);
}

typedef const WxeCertContext *ContextPointer;
ContextPointer WIN(CertCreateCertificateContext, 12) CertCreateCertificateContext(u32, const u8 *, u32);
ContextPointer WIN(CertDuplicateCertificateContext, 4)
CertDuplicateCertificateContext(const WxeCertContext *value) {
    if (value && wxe_trust_owns(value)) // ends with the verification, the copy must not
        return CertCreateCertificateContext(value->encoding, value->encoded, value->size);
    return value && context_ref(value, 1, 0, NULL) ? value : NULL;
}

static StoreContext *new_context(Bytes data) {
    AuthCertificate cert;
    Buffer b = {NULL, 0};
    if (!certificate_metadata(data, &cert) || !put_certificate(&b, NULL, &cert)) {
        error(BAD_MSG);
        return NULL;
    }
    StoreContext *c = malloc(sizeof *c + b.used);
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
    return c;
}

static ContextPointer expose(StoreContext *c, uintptr_t handle, u32 index) {
    c->value.store = (const void *)handle;
    c->owner = handle;
    c->index = index;
    c->refs = 1;
    c->holds = hold_store(handle);
    lock();
    c->next = contexts;
    contexts = c;
    unlock();
    return &c->value;
}

ContextPointer WIN(CertEnumCertificatesInStore, 8)
CertEnumCertificatesInStore(uintptr_t handle, const WxeCertContext *previous) {
    u32 index = 0;
    // First the store: the previous context may be the last to keep it open.
    Object *store = acquire(handle, 1, 0);
    int hold = store && previous && hold_store(handle);
    if (previous && !context_ref(previous, 0, handle, &index)) {
        if (hold) CertCloseStore(handle, 0);
        if (store) drop(store);
        return error(BAD_ARGUMENT), NULL;
    }
    if (!store) {
        error(INVALID_HANDLE);
        return NULL;
    }
    Bytes data = {0};
    u32 provider = store->provider;
    if (provider == 10 && index < sizeof root_certificates / sizeof root_certificates[0])
        data = root_certificates[index];
    if (!provider && __atomic_load_n(&store->ready, __ATOMIC_ACQUIRE) == 1) {
        // The certificates that came with a signed message
        Bytes certs = store->parsed.certificates, item;
        for (u32 i = 0; certs.n;) {
            if (!der(&certs, 0x30, NULL, &item)) {
                if (!der(&certs, certs.p[0], NULL, NULL)) break;
            } else if (i++ == index) {
                data = item;
                break;
            }
        }
    }
    if (provider == 2 || provider == NAMED_STORE) {
        lock();
        while (index < store->count && !store->entries[index].data) ++index;
        if (index < store->count)
            data = (Bytes){store->entries[index].data, store->entries[index].count};
        unlock();
    }
    StoreContext *c = data.p ? new_context(data) : NULL;
    drop(store);
    if (!data.p) error(0x80092004u); // CRYPT_E_NOT_FOUND
    ContextPointer found = c ? expose(c, handle, index) : NULL;
    if (hold) CertCloseStore(handle, 0);
    return found;
}

// The decoder and both marshalling passes operate on a private snapshot.
// Memory stores hold untrusted inputs separately from the TLS anchors.
static StoreContext *copy_context(u32 encoding, const u8 *data, u32 bytes, u8 **copy) {
    if ((encoding & 0xffff) != 1 || !data || !bytes || bytes > 65536) {
        error(BAD_ARGUMENT);
        return NULL;
    }
    *copy = malloc(bytes);
    if (!*copy) {
        error(NO_MEMORY);
        return NULL;
    }
    memcpy(*copy, data, bytes);
    StoreContext *c = new_context((Bytes){*copy, bytes});
    if (!c) free(*copy);
    return c;
}

ContextPointer WIN(CertCreateCertificateContext, 12)
CertCreateCertificateContext(u32 encoding, const u8 *data, u32 bytes) {
    u8 *copy;
    StoreContext *c = copy_context(encoding, data, bytes, &copy);
    if (!c) return NULL;
    free(copy);
    return expose(c, 0, 0);
}

int WIN(CertAddEncodedCertificateToStore, 24)
CertAddEncodedCertificateToStore(uintptr_t handle, u32 encoding, const u8 *data, u32 bytes,
                                 u32 disposition, ContextPointer *out) {
    if (out) *out = NULL;
    if (disposition != 1 && disposition != 2 && disposition != 4) return error(50);
    Object *store = acquire(handle, 1, 0);
    if (!store) return error(INVALID_HANDLE);
    if (store->provider != 2 && (store->provider != NAMED_STORE || !(store->ready & 2))) {
        drop(store);
        return error(5);
    }
    u8 *copy;
    StoreContext *c = copy_context(encoding, data, bytes, &copy);
    if (!c) {
        drop(store);
        return 0;
    }
    lock();
    u32 index = store->count;
    if (disposition != 4) {
        for (u32 i = 0; i < store->count; ++i) {
            Blob b = store->entries[i];
            if (b.data && b.count == bytes && !__builtin_memcmp(b.data, copy, bytes)) {
                index = i;
                break;
            }
        }
    }
    u32 code = 0;
    if (index < store->count) {
        if (disposition == 1) code = 0x80092005u; // CRYPT_E_EXISTS
    } else if (index >= STORE_ENTRIES) code = NO_MEMORY;
    else {
        store->entries[store->count++] = (Blob){bytes, copy};
        copy = NULL;
    }
    int added = !copy;
    unlock();
    if (added && store->provider == NAMED_STORE && (code = save_named(store, data, bytes))) {
        lock();
        free(store->entries[index].data);
        store->entries[index] = (Blob){0};
        unlock();
    }
    drop(store);
    free(copy);
    if (out && !code) *out = expose(c, handle, index);
    else free(c);
    return code ? error(code) : 1;
}

int WIN(CertAddCertificateContextToStore, 16)
CertAddCertificateContextToStore(uintptr_t handle, ContextPointer c, u32 disposition, ContextPointer *out) {
    if (!c) return error(BAD_ARGUMENT);
    return CertAddEncodedCertificateToStore(handle, c->encoding, c->encoded, c->size, disposition, out);
}

// A link shares the certificate, which nothing here can change.
int WIN(CertAddCertificateLinkToStore, 16)
CertAddCertificateLinkToStore(uintptr_t handle, ContextPointer c, u32 disposition, ContextPointer *out) {
    return CertAddCertificateContextToStore(handle, c, disposition, out);
}

// The context is released in every case. It must come from its store.
int WIN(CertDeleteCertificateFromStore, 4) CertDeleteCertificateFromStore(const WxeCertContext *value) {
    if (!value) return error(BAD_ARGUMENT);
    Object *store = acquire((uintptr_t)value->store, 1, 0);
    u32 next = 0, code = store ? 5 : INVALID_HANDLE; // a system store is fixed
    if (!context_ref(value, 1, (uintptr_t)value->store, &next)) code = BAD_ARGUMENT;
    else {
        if (store && (store->provider == 2 || (store->provider == NAMED_STORE && (store->ready & 2)))) {
            code = store->provider == NAMED_STORE ? remove_named(store, value->encoded, value->size) : 0;
            lock();
            Blob *b = store->entries + next - 1;
            if (!code && next <= store->count && b->data && b->count == value->size &&
                !__builtin_memcmp(b->data, value->encoded, b->count)) {
                free(b->data);
                *b = (Blob){0};
            }
            unlock();
        }
        context_ref(value, 0, 0, NULL);
        context_ref(value, 0, 0, NULL);
    }
    if (store) drop(store);
    return code ? error(code) : 1;
}

// Every store is already in its final state: the system stores are fixed and
// a memory store has nothing behind it. A change event is never signaled.
int WIN(CertControlStore, 16) CertControlStore(uintptr_t handle, u32 flags, u32 control, const void *value) {
    (void)value;
    Object *store = acquire(handle, 1, 0);
    if (!store) return error(INVALID_HANDLE);
    drop(store);
    if (flags & ~3u) return error(BAD_ARGUMENT);
    return (control >= 1 && control <= 5) || error(50);
}

// Return only immutable built-in trust data. Memory stores cannot
// contribute anchors to the verification path.
Bytes wxe_tls_root(u32 index) {
    return index < sizeof root_certificates / sizeof root_certificates[0]
        ? root_certificates[index] : (Bytes){0};
}

int wxe_certificate_metadata(Bytes data, AuthCertificate *cert) {
    return certificate_metadata(data, cert);
}
