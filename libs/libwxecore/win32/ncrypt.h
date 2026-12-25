// SPDX-License-Identifier: MIT
// CNG key storage with the software provider. Only public RSA keys that a
// caller imports exist, and only until they are released. Nothing is saved,
// so there are no named or private keys and no operations that need them.
extern void *malloc(size_t);
extern void free(void *);

enum {
    NTE_BAD_SIGNATURE = 0x80090006u,
    NTE_BAD_FLAGS = 0x80090009u,
    NTE_NOT_FOUND = 0x80090011u,
    NTE_BAD_PROVIDER = 0x80090013u,
    NTE_BAD_KEYSET = 0x80090016u,
    NTE_INVALID_HANDLE = 0x80090026u,
    NTE_INVALID_PARAMETER = 0x80090027u,
    NTE_BUFFER_TOO_SMALL = 0x80090028u,
    NTE_NOT_SUPPORTED = 0x80090029u,
    NTE_NO_MEMORY = 0x8009000eu,
    NTE_BAD_DATA = 0x80090005u,
    SILENT = 0x40,
    PERSIST_ONLY = 0x40000000,
    PAD_PKCS1 = 2,
    PAD_PSS = 8,
    STORED_KEYS = 256,
};

typedef struct KeyProperty {
    struct KeyProperty *next;
    u32 size;
    uint8_t *data;
    u16 name[65];
} KeyProperty;
typedef struct {
    uintptr_t id;
    u32 refs, bits;
    uintptr_t provider; // 0 for a provider itself
    br_rsa_public_key key;
    KeyProperty *properties;
    uint8_t bytes[1024 + 8];
} StoredKey;
static StoredKey *stored[STORED_KEYS];
static u32 stored_generation;
static const u16 software_provider[] = L"Microsoft Software Key Storage Provider";

static StoredKey *stored_get(uintptr_t id, int close) {
    lock();
    StoredKey *k = id ? stored[id >> 3 & (STORED_KEYS - 1)] : NULL;
    if (k && k->id != id) k = NULL;
    if (k && close) stored[id >> 3 & (STORED_KEYS - 1)] = NULL;
    else if (k) ++k->refs;
    unlock();
    return k;
}
static u32 stored_put(StoredKey *k, u32 status) {
    lock();
    int last = !--k->refs;
    unlock();
    if (last) {
        for (KeyProperty *p = k->properties, *next; p; p = next) {
            next = p->next;
            free(p);
        }
        free(k);
    }
    return status;
}
static u32 stored_publish(StoredKey *k, uintptr_t *out) {
    k->refs = 1;
    lock();
    for (u32 i = 0; i < STORED_KEYS; ++i) {
        if (stored[i]) continue;
        // Distinct from the kernel's and the algorithm handles.
        k->id = 0x54000000u | (++stored_generation & 0xfffu) << 11 | i << 3;
        stored[i] = k;
        *out = k->id;
        unlock();
        return 0;
    }
    unlock();
    free(k);
    return NTE_NO_MEMORY;
}
// 1 for a provider, 2 for a key, 0 for anything else.
static int stored_kind(uintptr_t id) {
    StoredKey *k = stored_get(id, 0);
    int kind = k ? k->provider ? 2 : 1 : 0;
    if (k) stored_put(k, 0);
    return kind;
}
static u32 key_only(uintptr_t id, u32 status) { return stored_kind(id) == 2 ? status : NTE_INVALID_HANDLE; }
static u32 wide_size(const u16 *s) {
    u32 n = 0;
    while (s[n++]) {}
    return n * 2;
}

typedef struct { u16 *name, *comment; } ProviderName;
u32 WIN(NCryptEnumStorageProviders, 12)
NCryptEnumStorageProviders(u32 *count, ProviderName **providers, u32 flags) {
    if (!count || !providers) return NTE_INVALID_PARAMETER;
    *count = 0;
    *providers = NULL;
    if (flags & ~SILENT) return NTE_BAD_FLAGS;
    ProviderName *list = malloc(sizeof *list + sizeof software_provider + 2);
    if (!list) return NTE_NO_MEMORY;
    list->name = (u16 *)(list + 1);
    memcpy(list->name, software_provider, sizeof software_provider);
    list->comment = list->name + sizeof software_provider / 2;
    *list->comment = 0;
    *count = 1;
    *providers = list;
    return 0;
}

u32 WIN(NCryptOpenStorageProvider, 12)
NCryptOpenStorageProvider(uintptr_t *provider, const u16 *name, u32 flags) {
    if (!provider) return NTE_INVALID_PARAMETER;
    *provider = 0;
    if (flags & ~SILENT) return NTE_BAD_FLAGS;
    if (name && !equal(name, software_provider)) return NTE_BAD_PROVIDER;
    StoredKey *k = malloc(sizeof *k);
    if (!k) return NTE_NO_MEMORY;
    memset(k, 0, sizeof *k);
    return stored_publish(k, provider);
}

// Only RSA keys can be imported and used here.
u32 WIN(NCryptIsAlgSupported, 12)
NCryptIsAlgSupported(uintptr_t provider, const u16 *alg, u32 flags) {
    if (stored_kind(provider) != 1) return NTE_INVALID_HANDLE;
    if (!alg) return NTE_INVALID_PARAMETER;
    if (flags & ~SILENT) return NTE_BAD_FLAGS;
    return equal(alg, L"RSA") ? 0 : NTE_NOT_SUPPORTED;
}

u32 WIN(NCryptFreeObject, 4) NCryptFreeObject(uintptr_t object) {
    StoredKey *k = stored_get(object, 1);
    return k ? stored_put(k, 0) : NTE_INVALID_HANDLE;
}
// The only buffers this file hands out are provider lists.
u32 WIN(NCryptFreeBuffer, 4) NCryptFreeBuffer(void *buffer) {
    if (!buffer) return NTE_INVALID_PARAMETER;
    free(buffer);
    return 0;
}

static int public_blob(const u16 *type) { return type && (equal(type, L"RSAPUBLICBLOB") || equal(type, L"PUBLICBLOB")); }

// BCRYPT_RSAKEY_BLOB: magic, bits, sizes of exponent, modulus and both
// primes, then the numbers with the most significant byte first.
u32 WIN(NCryptImportKey, 32)
NCryptImportKey(uintptr_t provider, uintptr_t wrapping_key, const u16 *type, void *params,
                uintptr_t *key, const uint8_t *input, u32 length, u32 flags) {
    if (stored_kind(provider) != 1) return NTE_INVALID_HANDLE;
    if (!key || !input || !type) return NTE_INVALID_PARAMETER;
    if (flags & ~SILENT) return NTE_BAD_FLAGS;
    if (wrapping_key || params || !public_blob(type)) return NTE_NOT_SUPPORTED;
    u32 head[6];
    if (length < sizeof head) return NTE_BAD_DATA;
    memcpy(head, input, sizeof head);
    if (head[0] != 0x31415352) return NTE_NOT_SUPPORTED; // Other algorithms
    u32 e = head[2], n = head[3];
    if (!e || e > 8 || !n || n > 1024 || head[4] || head[5] || length != sizeof head + e + n ||
        !head[1] || head[1] > n * 8 || head[1] + 7 < n * 8) return NTE_BAD_DATA;
    StoredKey *k = malloc(sizeof *k);
    if (!k) return NTE_NO_MEMORY;
    memset(k, 0, sizeof *k);
    memcpy(k->bytes, input + sizeof head, e + n);
    k->provider = provider;
    k->bits = head[1];
    k->key = (br_rsa_public_key){k->bytes + e, n, k->bytes, e};
    return stored_publish(k, key);
}

u32 WIN(NCryptExportKey, 32)
NCryptExportKey(uintptr_t key, uintptr_t wrapping_key, const u16 *type, void *params,
                uint8_t *output, u32 capacity, u32 *written, u32 flags) {
    StoredKey *k = stored_get(key, 0);
    if (!k) return NTE_INVALID_HANDLE;
    if (!k->provider) return stored_put(k, NTE_INVALID_HANDLE);
    if (!written || !type) return stored_put(k, NTE_INVALID_PARAMETER);
    if (flags & ~SILENT) return stored_put(k, NTE_BAD_FLAGS);
    if (wrapping_key || params || !public_blob(type)) return stored_put(k, NTE_NOT_SUPPORTED);
    u32 head[6] = {0x31415352, k->bits, (u32)k->key.elen, (u32)k->key.nlen, 0, 0};
    *written = sizeof head + head[2] + head[3];
    if (output && capacity < *written) return stored_put(k, NTE_BUFFER_TOO_SMALL);
    if (output) {
        memcpy(output, head, sizeof head);
        memcpy(output + sizeof head, k->bytes, head[2] + head[3]);
    }
    return stored_put(k, 0);
}

u32 WIN(NCryptGetProperty, 24)
NCryptGetProperty(uintptr_t object, const u16 *property, void *out, u32 capacity, u32 *written, u32 flags) {
    StoredKey *k = stored_get(object, 0);
    if (!k) return NTE_INVALID_HANDLE;
    if (!property || !written) return stored_put(k, NTE_INVALID_PARAMETER);
    const void *value = NULL;
    u32 number, size = 0;
    uintptr_t handle = k->provider;
    KeyProperty *own = NULL;
    lock();
    for (own = k->properties; own && !equal(own->name, property); own = own->next) {}
    if (own) value = own->data, size = own->size;
    else if (flags & PERSIST_ONLY) {
    } else if (!k->provider) {
        if (equal(property, L"Name")) value = software_provider, size = sizeof software_provider;
        else if (equal(property, L"Impl Type")) number = 2, value = &number, size = 4; // Software
    } else if (equal(property, L"Algorithm Name") || equal(property, L"Algorithm Group"))
        value = L"RSA", size = 8;
    else if (equal(property, L"Length")) number = k->bits, value = &number, size = 4;
    else if (equal(property, L"Block Length")) number = (u32)k->key.nlen, value = &number, size = 4;
    else if (equal(property, L"Export Policy") || equal(property, L"Key Type")) number = 0, value = &number, size = 4;
    else if (equal(property, L"Key Usage")) number = 0xffffff, value = &number, size = 4;
    else if (equal(property, L"Provider Handle")) value = &handle, size = sizeof handle;
    u32 status = !value ? NTE_NOT_FOUND : out && capacity < size ? NTE_BUFFER_TOO_SMALL : 0;
    if (value) *written = size;
    if (!status && out) memcpy(out, value, size);
    unlock();
    return stored_put(k, status);
}

// Properties of a caller's own live as long as the key. The fixed ones of an
// imported public key cannot change.
u32 WIN(NCryptSetProperty, 20)
NCryptSetProperty(uintptr_t object, const u16 *property, const void *input, u32 length, u32 flags) {
    StoredKey *k = stored_get(object, 0);
    if (!k) return NTE_INVALID_HANDLE;
    if (!property || (!input && length) || length > 65536 || wide_size(property) > sizeof k->properties->name)
        return stored_put(k, NTE_INVALID_PARAMETER);
    if (!(flags & PERSIST_ONLY)) return stored_put(k, NTE_NOT_SUPPORTED);
    KeyProperty *p = malloc(sizeof *p + length), *old = NULL;
    if (!p) return stored_put(k, NTE_NO_MEMORY);
    memcpy(p->name, property, wide_size(property));
    p->data = (uint8_t *)(p + 1);
    p->size = length;
    if (length) memcpy(p->data, input, length);
    lock();
    for (KeyProperty **slot = &k->properties; *slot; slot = &(*slot)->next)
        if (equal((*slot)->name, property)) {
            old = *slot;
            *slot = old->next;
            break;
        }
    p->next = k->properties;
    k->properties = p;
    unlock();
    free(old);
    return stored_put(k, 0);
}

u32 WIN(NCryptVerifySignature, 28)
NCryptVerifySignature(uintptr_t key, const void *padding, const uint8_t *hash, u32 length,
                      const uint8_t *signature, u32 signature_length, u32 flags) {
    static const uint8_t *const ids[] = {NULL, BR_HASH_OID_SHA1, BR_HASH_OID_SHA256, BR_HASH_OID_SHA384, BR_HASH_OID_SHA512};
    StoredKey *k = stored_get(key, 0);
    if (!k) return NTE_INVALID_HANDLE;
    if (!k->provider) return stored_put(k, NTE_INVALID_HANDLE);
    const struct { const u16 *name; u32 salt; } *info = padding;
    if (!info || !hash || !signature || !length || length > 64) return stored_put(k, NTE_INVALID_PARAMETER);
    if ((flags & ~(SILENT | PAD_PKCS1 | PAD_PSS)) || !(flags & PAD_PKCS1) == !(flags & PAD_PSS))
        return stored_put(k, NTE_BAD_FLAGS);
    u32 which = DIGESTS;
    if (info->name) {
        for (which = 0; which < DIGESTS && !equal(info->name, digests[which].name); ++which) {}
        if (which == DIGESTS) return stored_put(k, NTE_NOT_SUPPORTED);
        if (length != digests[which].size) return stored_put(k, NTE_INVALID_PARAMETER);
    }
    // MD5 has no identifier in the verifier. Without a name the signature
    // holds the bare hash, which PKCS #1 allows.
    if ((flags & PAD_PSS) ? which == DIGESTS : !which) return stored_put(k, NTE_NOT_SUPPORTED);
    int valid;
    if (flags & PAD_PSS) {
        const br_hash_class *type = digests[which].type;
        valid = br_rsa_i31_pss_vrfy(signature, signature_length, type, type, hash, info->salt, &k->key) == 1;
    } else {
        uint8_t actual[64], different = 0;
        valid = br_rsa_i31_pkcs1_vrfy(signature, signature_length, which == DIGESTS ? NULL : ids[which],
                                      length, &k->key, actual) == 1;
        for (u32 i = 0; valid && i < length; ++i) different |= actual[i] ^ hash[i];
        valid = valid && !different;
    }
    return stored_put(k, valid ? 0 : NTE_BAD_SIGNATURE);
}

// ---- Operations that need a named or a private key
u32 WIN(NCryptOpenKey, 20)
NCryptOpenKey(uintptr_t provider, uintptr_t *key, const u16 *name, u32 spec, u32 flags) {
    (void)spec; (void)flags;
    if (stored_kind(provider) != 1) return NTE_INVALID_HANDLE;
    if (!key || !name) return NTE_INVALID_PARAMETER;
    *key = 0;
    return NTE_BAD_KEYSET;
}
u32 WIN(NCryptCreatePersistedKey, 24)
NCryptCreatePersistedKey(uintptr_t provider, uintptr_t *key, const u16 *alg,
                         const u16 *name, u32 spec, u32 flags) {
    (void)key; (void)alg; (void)name; (void)spec; (void)flags;
    return stored_kind(provider) == 1 ? NTE_NOT_SUPPORTED : NTE_INVALID_HANDLE;
}
u32 WIN(NCryptDecrypt, 32)
NCryptDecrypt(uintptr_t key, const void *input, u32 length, void *padding, void *out,
              u32 capacity, u32 *written, u32 flags) {
    (void)input; (void)length; (void)padding; (void)out; (void)capacity; (void)written; (void)flags;
    return key_only(key, NTE_NOT_SUPPORTED);
}
u32 WIN(NCryptSecretAgreement, 16)
NCryptSecretAgreement(uintptr_t private_key, uintptr_t public_key, uintptr_t *secret, u32 flags) {
    (void)public_key; (void)secret; (void)flags;
    return key_only(private_key, NTE_NOT_SUPPORTED);
}
u32 WIN(NCryptDeriveKey, 28)
NCryptDeriveKey(uintptr_t secret, const u16 *kdf, void *parameters, void *out,
                u32 capacity, u32 *written, u32 flags) {
    (void)secret; (void)kdf; (void)parameters; (void)out; (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE; // No secret can exist.
}
u32 WIN(NCryptSignHash, 32)
NCryptSignHash(uintptr_t key, void *padding, const void *hash, u32 length, void *out,
               u32 capacity, u32 *written, u32 flags) {
    (void)padding; (void)hash; (void)length; (void)out; (void)capacity; (void)written; (void)flags;
    return key_only(key, NTE_NOT_SUPPORTED);
}
u32 WIN(NCryptFinalizeKey, 8) NCryptFinalizeKey(uintptr_t key, u32 flags) {
    (void)flags;
    return key_only(key, NTE_NOT_SUPPORTED); // An imported key is final.
}
u32 WIN(NCryptDeleteKey, 8) NCryptDeleteKey(uintptr_t key, u32 flags) {
    (void)flags;
    return key_only(key, NTE_NOT_SUPPORTED); // Nothing is saved.
}
