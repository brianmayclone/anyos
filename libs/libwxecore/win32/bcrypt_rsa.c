// SPDX-License-Identifier: MIT
// Public RSA keys of CNG for PE32 and PE32+: import, export and the check of
// PKCS #1 and PSS signatures. Private keys and encryption are not offered.
#include "dispatcher.h"
#include "bcrypt_rsa.h"
#include <bearssl.h>

extern void *memcpy(void *, const void *, size_t);
extern void *memset(void *, int, size_t);

enum {
    INVALID_HANDLE = 0xc0000008u,
    INVALID_PARAMETER = 0xc000000du,
    NO_MEMORY = 0xc0000017u,
    BUFFER_TOO_SMALL = 0xc0000023u,
    NOT_SUPPORTED = 0xc00000bbu,
    INVALID_BUFFER_SIZE = 0xc0000206u,
    INVALID_SIGNATURE = 0xc000a000u,
    PAD_PKCS1 = 2,
    PAD_PSS = 8,
    MAGIC = 0x31415352, // "RSA1"
    HEAD = 24,
    KEYS = 64,
    LARGEST = 512, // bytes of a 4096 bit modulus, the most BearSSL takes
    EXPONENT = 8,
};

typedef struct {
    uintptr_t id;
    u32 n_size, e_size;
    uint8_t n[LARGEST], e[EXPONENT];
} Key;
static Key keys[KEYS];
static u32 generation;
static uint8_t busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int get(uintptr_t id, Key *out) {
    lock();
    const Key *key = &keys[id & (KEYS - 1)];
    int found = id && key->id == id;
    if (found) memcpy(out, key, sizeof *out);
    unlock();
    return found;
}

static u32 key_bits(const Key *key) {
    u32 bits = key->n_size * 8;
    for (u32 top = key->n[0]; !(top & 0x80); top <<= 1) --bits;
    return bits;
}
u32 wxe_rsa_bits(uintptr_t id) {
    Key key;
    return get(id, &key) ? key_bits(&key) : 0;
}
int wxe_rsa_destroy(uintptr_t id) {
    lock();
    Key *key = &keys[id & (KEYS - 1)];
    int found = id && key->id == id;
    if (found) key->id = 0;
    unlock();
    return found;
}

// BCRYPT_RSAKEY_BLOB, the exponent and the modulus, most significant byte first.
u32 wxe_rsa_import(const u16 *type, uintptr_t *out, const uint8_t *blob, u32 size) {
    if (!same(type, L"RSAPUBLICBLOB") && !same(type, L"PUBLICBLOB")) return NOT_SUPPORTED;
    u32 head[HEAD / 4];
    if (size < HEAD) return INVALID_BUFFER_SIZE;
    memcpy(head, blob, HEAD);
    if (head[0] != MAGIC) return INVALID_PARAMETER;
    Key key = {.e_size = head[2], .n_size = head[3]};
    if (key.n_size > LARGEST || key.e_size > EXPONENT) return NOT_SUPPORTED;
    if (!key.n_size || !key.e_size || size != HEAD + key.e_size + key.n_size) return INVALID_BUFFER_SIZE;
    memcpy(key.e, blob + HEAD, key.e_size);
    memcpy(key.n, blob + HEAD + key.e_size, key.n_size);
    // Both numbers are odd, and the length says what the modulus has.
    if (!key.n[0] || !(key.n[key.n_size - 1] & 1) || !(key.e[key.e_size - 1] & 1) ||
        key_bits(&key) != head[1] || head[1] < 512)
        return INVALID_PARAMETER;
    u32 e = 0; // an exponent of one would let every signature pass
    for (u32 i = 0; i < key.e_size; ++i) e |= i + 1 == key.e_size ? key.e[i] & ~1u : key.e[i];
    if (!e) return INVALID_PARAMETER;
    lock();
    for (u32 i = 0; i < KEYS; ++i) {
        if (keys[i].id) continue;
        // Behind the handles of bcrypt_ecdsa.c.
        key.id = 0x53800000u | ((++generation & 0xffffu) << 6) | i;
        memcpy(&keys[i], &key, sizeof key);
        unlock();
        *out = key.id;
        return 0;
    }
    unlock();
    return NO_MEMORY;
}

u32 wxe_rsa_export(uintptr_t id, const u16 *type, uint8_t *out, u32 capacity, u32 *written) {
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    if (!same(type, L"RSAPUBLICBLOB") && !same(type, L"PUBLICBLOB")) return NOT_SUPPORTED;
    *written = HEAD + key.e_size + key.n_size;
    if (!out) return 0;
    if (capacity < *written) return BUFFER_TOO_SMALL;
    u32 head[HEAD / 4] = {MAGIC, key_bits(&key), key.e_size, key.n_size, 0, 0};
    memcpy(out, head, HEAD);
    memcpy(out + HEAD, key.e, key.e_size);
    memcpy(out + HEAD + key.e_size, key.n, key.n_size);
    return 0;
}

static const struct {
    const u16 *name;
    const br_hash_class *type;
    u32 size;
    const uint8_t *oid; // with its length in front, NULL for PSS only
} digests[] = {
    {L"SHA1", &br_sha1_vtable, 20, BR_HASH_OID_SHA1},
    {L"SHA256", &br_sha256_vtable, 32, BR_HASH_OID_SHA256},
    {L"SHA384", &br_sha384_vtable, 48, BR_HASH_OID_SHA384},
    {L"SHA512", &br_sha512_vtable, 64, BR_HASH_OID_SHA512},
};
enum { DIGESTS = sizeof digests / sizeof *digests };

u32 wxe_rsa_verify(uintptr_t id, const void *padding, const uint8_t *hash, u32 length,
                   const uint8_t *signature, u32 size, u32 flags) {
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    const struct { const u16 *digest; u32 salt; } *info = padding; // the salt for PSS only
    if (!info || (flags != PAD_PKCS1 && flags != PAD_PSS)) return INVALID_PARAMETER;
    u32 d = 0;
    if (info->digest) {
        while (d < DIGESTS && !same(info->digest, digests[d].name)) ++d;
        if (d == DIGESTS) return NOT_SUPPORTED;
        if (length != digests[d].size) return INVALID_PARAMETER;
    } else if (flags == PAD_PSS || length > 64) {
        return INVALID_PARAMETER;
    }
    if (size != key.n_size) return INVALID_SIGNATURE;
    br_rsa_public_key pk = {key.n, key.n_size, key.e, key.e_size};
    if (flags == PAD_PSS) {
        const br_hash_class *type = digests[d].type;
        return br_rsa_i31_pss_vrfy(signature, size, type, type, hash, info->salt, &pk) == 1 ? 0 : INVALID_SIGNATURE;
    }
    uint8_t found[64], differs = 0;
    if (br_rsa_i31_pkcs1_vrfy(signature, size, info->digest ? digests[d].oid : NULL, length, &pk, found) != 1)
        return INVALID_SIGNATURE;
    for (u32 i = 0; i < length; ++i) differs |= found[i] ^ hash[i];
    return differs ? INVALID_SIGNATURE : 0;
}
