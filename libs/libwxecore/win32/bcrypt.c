// SPDX-License-Identifier: MIT
// CNG digests, HMAC, PBKDF2 and RNG for PE32 and PE32+. No provider fallback
// for named providers, kernel dispatch or other algorithms.
#include "dispatcher.h"
#include <bearssl.h>

extern uint8_t __stdcall SystemFunction036(void *, u32);
extern void *memcpy(void *, const void *, size_t);
extern void *memset(void *, int, size_t);

#ifndef _M_IX86
// WXE has no registered key storage providers. BCrypt algorithm handles
// and verification-only CryptoAPI providers are not persisted key stores.
enum {
    NTE_BAD_FLAGS = 0x80090009u,
    NTE_BAD_PROVIDER = 0x80090013u,
    NTE_INVALID_HANDLE = 0x80090026u,
    NTE_INVALID_PARAMETER = 0x80090027u,
};

u32 WIN(NCryptEnumStorageProviders, 12)
NCryptEnumStorageProviders(u32 *count, void **providers, u32 flags) {
    if (!count || !providers) return NTE_INVALID_PARAMETER;
    *count = 0;
    *providers = NULL;
    return (flags & ~0x40u) ? NTE_BAD_FLAGS : 0; // NCRYPT_SILENT_FLAG
}

u32 WIN(NCryptOpenStorageProvider, 12)
NCryptOpenStorageProvider(uintptr_t *provider, const u16 *name, u32 flags) {
    (void)name;
    if (!provider) return NTE_INVALID_PARAMETER;
    *provider = 0;
    return flags ? NTE_BAD_FLAGS : NTE_BAD_PROVIDER;
}

// Every operation below requires a provider-issued handle. Reject all
// handles before touching caller data until storage registration exists.
// In particular, never accept a BCrypt handle here or claim a key was saved.
u32 WIN(NCryptOpenKey, 20)
NCryptOpenKey(uintptr_t provider, uintptr_t *key, const u16 *name, u32 spec, u32 flags) {
    (void)provider; (void)key; (void)name; (void)spec; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptGetProperty, 24)
NCryptGetProperty(uintptr_t object, const u16 *property, void *out, u32 capacity, u32 *written, u32 flags) {
    (void)object; (void)property; (void)out; (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptDecrypt, 32)
NCryptDecrypt(uintptr_t key, const void *input, u32 length, void *padding, void *out,
              u32 capacity, u32 *written, u32 flags) {
    (void)key; (void)input; (void)length; (void)padding;
    (void)out; (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptSecretAgreement, 16)
NCryptSecretAgreement(uintptr_t private_key, uintptr_t public_key, uintptr_t *secret, u32 flags) {
    (void)private_key; (void)public_key; (void)secret; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptDeriveKey, 28)
NCryptDeriveKey(uintptr_t secret, const u16 *kdf, void *parameters, void *out,
                u32 capacity, u32 *written, u32 flags) {
    (void)secret; (void)kdf; (void)parameters; (void)out;
    (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptSignHash, 32)
NCryptSignHash(uintptr_t key, void *padding, const void *hash, u32 length, void *out,
               u32 capacity, u32 *written, u32 flags) {
    (void)key; (void)padding; (void)hash; (void)length;
    (void)out; (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptCreatePersistedKey, 24)
NCryptCreatePersistedKey(uintptr_t provider, uintptr_t *key, const u16 *alg,
                         const u16 *name, u32 spec, u32 flags) {
    (void)provider; (void)key; (void)alg; (void)name; (void)spec; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptImportKey, 32)
NCryptImportKey(uintptr_t provider, uintptr_t wrapping_key, const u16 *type, void *params,
                uintptr_t *key, const void *input, u32 length, u32 flags) {
    (void)provider; (void)wrapping_key; (void)type; (void)params; (void)key; (void)input; (void)length; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptExportKey, 32)
NCryptExportKey(uintptr_t key, uintptr_t wrapping_key, const u16 *type, void *params,
                void *output, u32 capacity, u32 *written, u32 flags) {
    (void)key; (void)wrapping_key; (void)type; (void)params; (void)output; (void)capacity; (void)written; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptSetProperty, 20)
NCryptSetProperty(uintptr_t object, const u16 *property, const void *input, u32 length, u32 flags) {
    (void)object; (void)property; (void)input; (void)length; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptFinalizeKey, 8) NCryptFinalizeKey(uintptr_t key, u32 flags) {
    (void)key; (void)flags;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptDeleteKey, 8) NCryptDeleteKey(uintptr_t key, u32 flags) {
    (void)key; (void)flags;
    return NTE_INVALID_HANDLE;
}

// Until a provider can issue an object or allocate a result buffer there
// are no valid NCrypt objects or allocations to release.
u32 WIN(NCryptFreeObject, 4) NCryptFreeObject(uintptr_t object) {
    (void)object;
    return NTE_INVALID_HANDLE;
}
u32 WIN(NCryptFreeBuffer, 4) NCryptFreeBuffer(void *buffer) {
    (void)buffer;
    return NTE_INVALID_PARAMETER;
}
#endif

enum {
    INVALID_HANDLE = 0xc0000008u,
    INVALID_PARAMETER = 0xc000000du,
    NO_MEMORY = 0xc0000017u,
    BUFFER_TOO_SMALL = 0xc0000023u,
    NOT_SUPPORTED = 0xc00000bbu,
    NOT_FOUND = 0xc0000225u,
    UNSUCCESSFUL = 0xc0000001u,
    KEYED = 8, // BCRYPT_ALG_HANDLE_HMAC_FLAG
    REUSABLE = 0x20,
    RNG = 1,
    AES = 2,
    DIGEST = 16, // DIGEST + index into digests
    HASHES = 256,
    OBJECT = sizeof(br_hash_compat_context), // size asked of a caller that brings its own memory
};

typedef struct {
    const u16 *name;
    const br_hash_class *type;
    u32 size, block;
    u32 plain, keyed; // fixed handles that need no provider
} Digest;
static const Digest digests[] = {
    {L"MD5", &br_md5_vtable, 16, 64, 0x21, 0x91},
    {L"SHA1", &br_sha1_vtable, 20, 64, 0x31, 0xa1},
    {L"SHA256", &br_sha256_vtable, 32, 64, 0x41, 0xb1},
    {L"SHA384", &br_sha384_vtable, 48, 128, 0x51, 0xc1},
    {L"SHA512", &br_sha512_vtable, 64, 128, 0x61, 0xd1},
};
enum { DIGESTS = sizeof digests / sizeof *digests };

// Without a key only `inner` is used. HMAC keeps the states after both
// padded keys, so that a reusable object starts again without the key.
typedef struct {
    const Digest *digest;
    u32 keyed;
    br_hash_compat_context inner, start, outer;
} State;

static void wipe(void *p, size_t n) {
    volatile uint8_t *bytes = p;
    while (n--) *bytes++ = 0;
}
static void state_init(State *s, const Digest *d, int keyed, const uint8_t *key, u32 length) {
    s->digest = d;
    s->keyed = keyed;
    d->type->init(&s->start.vtable);
    if (keyed) {
        uint8_t pad[128] = {0};
        if (length > d->block) {
            d->type->update(&s->start.vtable, key, length);
            d->type->out(&s->start.vtable, pad);
            d->type->init(&s->start.vtable);
        } else if (length) {
            memcpy(pad, key, length);
        }
        for (u32 i = 0; i < d->block; ++i) pad[i] ^= 0x36;
        d->type->update(&s->start.vtable, pad, d->block);
        for (u32 i = 0; i < d->block; ++i) pad[i] ^= 0x36 ^ 0x5c;
        d->type->init(&s->outer.vtable);
        d->type->update(&s->outer.vtable, pad, d->block);
        wipe(pad, sizeof pad);
    }
    memcpy(&s->inner, &s->start, sizeof s->inner);
}
static void state_update(State *s, const void *data, u32 length) {
    if (length) s->digest->type->update(&s->inner.vtable, data, length);
}
// Leaves the state ready for the next message.
static void state_finish(State *s, uint8_t *out) {
    const br_hash_class *type = s->digest->type;
    if (s->keyed) {
        uint8_t inner[64];
        br_hash_compat_context outer;
        type->out(&s->inner.vtable, inner);
        memcpy(&outer, &s->outer, sizeof outer);
        type->update(&outer.vtable, inner, s->digest->size);
        type->out(&outer.vtable, out);
        wipe(&outer, sizeof outer);
        wipe(inner, sizeof inner);
    } else {
        type->out(&s->inner.vtable, out);
    }
    memcpy(&s->inner, &s->start, sizeof s->inner);
}

typedef struct {
    uintptr_t id;
    u32 kind, flags;
} Algorithm;

typedef struct {
    uintptr_t id;
    u32 reusable, done;
    State state;
} Hash;

static Algorithm algorithms[32];
static Hash hashes[HASHES];
static u32 generation;
static uint8_t busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static int equal(const u16 *s, const u16 *expected) {
    while (*s && *s == *expected)
        s++, expected++;
    return *s == *expected;
}

#ifdef _WIN64
#include "bcrypt_aes.h"
#endif

u32 WIN(BCryptOpenAlgorithmProvider, 16)
    BCryptOpenAlgorithmProvider(uintptr_t *out, const u16 *name, const u16 *provider, u32 flags) {
    if (!out)
        return INVALID_PARAMETER;
    *out = 0;
    if (!name || !*name)
        return INVALID_PARAMETER;
    u32 kind = equal(name, L"RNG") ? RNG : 0;
    for (u32 i = 0; i < DIGESTS; ++i)
        if (equal(name, digests[i].name)) kind = DIGEST + i;
#ifdef _WIN64
    if (equal(name, L"AES")) kind = AES;
#endif
    if (!kind || provider)
        return NOT_FOUND;
    if (flags & ~(kind >= DIGEST ? REUSABLE | KEYED : 0u))
        return NOT_SUPPORTED;
    lock();
    for (u32 i = 0; i < 32; i++) {
        if (algorithms[i].id)
            continue;
        // Leave the kernel handle range (0x52000000..0x52007fff) clear.
        uintptr_t h = 0x52400000u | ((++generation & 0x1ffffu) << 5) | i;
        algorithms[i] = (Algorithm){h, kind, flags};
        unlock();
        *out = h;
        return 0;
    }
    unlock();
    return NO_MEMORY;
}

u32 WIN(BCryptCloseAlgorithmProvider, 8) BCryptCloseAlgorithmProvider(uintptr_t h, u32 flags) {
    if (flags)
        return INVALID_PARAMETER;
    lock();
    Algorithm *a = &algorithms[h & 31];
    int valid = h && a->id == h;
    if (valid)
        a->id = 0;
    unlock();
    return valid ? 0 : INVALID_HANDLE;
}

// The digest behind an algorithm handle, or NULL. Call it with the lock held.
static const Digest *digest_of(uintptr_t h, u32 *flags) {
    for (u32 i = 0; i < DIGESTS; ++i)
        if (h == digests[i].plain || h == digests[i].keyed) {
            *flags = h == digests[i].keyed ? KEYED : 0;
            return &digests[i];
        }
    const Algorithm *a = &algorithms[h & 31];
    if (!h || a->id != h || a->kind < DIGEST) return NULL;
    *flags = a->flags;
    return &digests[a->kind - DIGEST];
}

u32 WIN(BCryptGetProperty, 24)
    BCryptGetProperty(uintptr_t h, const u16 *key, void *out, u32 size, u32 *required, u32 flags) {
    if (!required || !key || flags)
        return INVALID_PARAMETER;
    lock();
    Algorithm a = algorithms[h & 31];
    u32 kind = a.id == h ? a.kind : 0, ignored;
    const Hash *hash = &hashes[h & (HASHES - 1)];
    const Digest *digest = hash->id == h ? hash->state.digest : digest_of(h, &ignored);
    if (digest) kind = DIGEST;
#ifdef _WIN64
    if (h && aes_keys[h & 31].id == h) kind = AES;
#endif
    unlock();
    if (!h || !kind)
        return INVALID_HANDLE;
    u32 value;
    const void *data = &value;
    u32 length = sizeof(value);
    if (equal(key, L"AlgorithmName")) {
        const u16 *name = digest ? digest->name : kind == AES ? L"AES" : L"RNG";
        for (length = 2; name[length / 2 - 1]; length += 2) {}
        data = name;
#ifdef _WIN64
    } else if (kind == AES && equal(key, L"ObjectLength")) {
        value = sizeof(br_aes_ct_cbcdec_keys);
    } else if (kind == AES && equal(key, L"BlockLength")) {
        value = 16;
    } else if (kind == AES && equal(key, L"ChainingMode")) {
        data = L"ChainingModeCBC";
        length = sizeof(L"ChainingModeCBC");
#endif
    } else if (digest && equal(key, L"ObjectLength"))
        value = OBJECT;
    else if (digest && equal(key, L"HashDigestLength"))
        value = digest->size;
    else if (digest && equal(key, L"HashBlockLength"))
        value = digest->block;
    else
        return NOT_SUPPORTED;
    *required = length;
    if (out) {
        if (size < length)
            return BUFFER_TOO_SMALL;
        memcpy(out, data, length);
    }
    return 0;
}

static u32 store_hash(const State *state, u32 reusable, uintptr_t *out) {
    lock();
    for (u32 i = 0; i < HASHES; i++) {
        Hash *hash = &hashes[i];
        if (hash->id)
            continue;
        hash->id = 0x52800000u | ((++generation & 0x7fffu) << 8) | i;
        hash->done = 0;
        hash->reusable = reusable;
        memcpy(&hash->state, state, sizeof *state);
        *out = hash->id;
        unlock();
        return 0;
    }
    unlock();
    return NO_MEMORY;
}

// The state lives here. A caller's own memory is accepted but not needed.
u32 WIN(BCryptCreateHash, 28)
    BCryptCreateHash(uintptr_t h, uintptr_t *out, uint8_t *object, u32 length,
                     const uint8_t *key, u32 key_length, u32 flags) {
    if (!out)
        return INVALID_PARAMETER;
    *out = 0;
    if (flags & ~REUSABLE)
        return NOT_SUPPORTED;
    if ((!object && length) || (!key && key_length))
        return INVALID_PARAMETER;
    if (object && length < OBJECT)
        return BUFFER_TOO_SMALL;
    u32 mode;
    lock();
    const Digest *digest = digest_of(h, &mode);
    unlock();
    if (!digest)
        return INVALID_HANDLE;
    if (!(mode & KEYED) && key_length)
        return NOT_SUPPORTED;
    State state;
    state_init(&state, digest, mode & KEYED, key, key_length);
    u32 status = store_hash(&state, (flags | mode) & REUSABLE, out);
    wipe(&state, sizeof state);
    return status;
}

// Call these with the lock held.
static Hash *find_hash(uintptr_t h) {
    Hash *hash = &hashes[h & (HASHES - 1)];
    return h && hash->id == h ? hash : NULL;
}

u32 WIN(BCryptDuplicateHash, 20)
    BCryptDuplicateHash(uintptr_t h, uintptr_t *out, uint8_t *object, u32 length, u32 flags) {
    if (!out || flags || (!object && length))
        return INVALID_PARAMETER;
    *out = 0;
    if (object && length < OBJECT)
        return BUFFER_TOO_SMALL;
    State state;
    u32 reusable = 0;
    lock();
    const Hash *hash = find_hash(h);
    int valid = hash && !hash->done;
    if (valid) {
        memcpy(&state, &hash->state, sizeof state);
        reusable = hash->reusable;
    }
    unlock();
    if (!valid)
        return INVALID_HANDLE;
    u32 status = store_hash(&state, reusable, out);
    wipe(&state, sizeof state);
    return status;
}

u32 WIN(BCryptHashData, 16) BCryptHashData(uintptr_t h, const void *data, u32 count, u32 flags) {
    if ((!data && count) || flags)
        return INVALID_PARAMETER;
    lock();
    Hash *hash = find_hash(h);
    if (!hash || hash->done) {
        unlock();
        return INVALID_HANDLE;
    }
    state_update(&hash->state, data, count);
    unlock();
    return 0;
}

u32 WIN(BCryptFinishHash, 16) BCryptFinishHash(uintptr_t h, void *out, u32 length, u32 flags) {
    if (!out || flags)
        return INVALID_PARAMETER;
    lock();
    Hash *hash = find_hash(h);
    u32 status = !hash || hash->done ? INVALID_HANDLE
               : length != hash->state.digest->size ? INVALID_PARAMETER : 0;
    if (!status) {
        state_finish(&hash->state, out);
        if (!hash->reusable)
            hash->done = 1;
    }
    unlock();
    return status;
}

u32 WIN(BCryptDestroyHash, 4) BCryptDestroyHash(uintptr_t h) {
    lock();
    Hash *hash = find_hash(h);
    if (hash)
        wipe(hash, sizeof *hash);
    unlock();
    return hash ? 0 : INVALID_HANDLE;
}

u32 WIN(BCryptHash, 28)
    BCryptHash(uintptr_t h, const uint8_t *key, u32 key_length, const void *data, u32 count,
               void *out, u32 length) {
    if ((!key && key_length) || (!data && count) || !out)
        return INVALID_PARAMETER;
    u32 mode;
    lock();
    const Digest *digest = digest_of(h, &mode);
    unlock();
    if (!digest)
        return INVALID_HANDLE;
    if (!(mode & KEYED) && key_length)
        return NOT_SUPPORTED;
    if (length != digest->size)
        return INVALID_PARAMETER;
    State state;
    state_init(&state, digest, mode & KEYED, key, key_length);
    state_update(&state, data, count);
    state_finish(&state, out);
    wipe(&state, sizeof state);
    return 0;
}

u32 WIN(BCryptDeriveKeyPBKDF2, 40)
    BCryptDeriveKeyPBKDF2(uintptr_t h, const uint8_t *password, u32 password_length, const uint8_t *salt,
                          u32 salt_length, uint64_t rounds, uint8_t *out, u32 length, u32 flags) {
    if ((!password && password_length) || (!salt && salt_length) || !rounds || !out || !length || flags)
        return INVALID_PARAMETER;
    u32 mode;
    lock();
    const Digest *digest = digest_of(h, &mode);
    unlock();
    if (!digest)
        return INVALID_HANDLE;
    if (!(mode & KEYED))
        return INVALID_PARAMETER;
    State state;
    uint8_t turn[64], block[64];
    state_init(&state, digest, 1, password, password_length);
    for (u32 index = 1; length; ++index) {
        const uint8_t number[4] = {(uint8_t)(index >> 24), (uint8_t)(index >> 16), (uint8_t)(index >> 8), (uint8_t)index};
        state_update(&state, salt, salt_length);
        state_update(&state, number, 4);
        state_finish(&state, turn);
        memcpy(block, turn, digest->size);
        for (uint64_t round = 1; round < rounds; ++round) {
            state_update(&state, turn, digest->size);
            state_finish(&state, turn);
            for (u32 i = 0; i < digest->size; ++i) block[i] ^= turn[i];
        }
        u32 part = length < digest->size ? length : digest->size;
        memcpy(out, block, part);
        out += part;
        length -= part;
    }
    wipe(&state, sizeof state);
    wipe(turn, sizeof turn);
    wipe(block, sizeof block);
    return 0;
}

// The restriction to approved algorithms is a policy that nobody sets here.
u32 WIN(BCryptGetFipsAlgorithmMode, 4) BCryptGetFipsAlgorithmMode(uint8_t *enabled) {
    if (!enabled) return INVALID_PARAMETER;
    *enabled = 0;
    return 0;
}

u32 WIN(BCryptGenRandom, 16) BCryptGenRandom(uintptr_t h, void *out, u32 count, u32 flags) {
    if (!out || (flags & ~3u))
        return INVALID_PARAMETER;
    if (flags & 2) { // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        if (h)
            return INVALID_PARAMETER;
    } else if (h != 0x81) { // BCRYPT_RNG_ALG_HANDLE needs no provider allocation.
        lock();
        Algorithm a = algorithms[h & 31];
        unlock();
        if (!h || a.id != h || a.kind != RNG)
            return INVALID_HANDLE;
    }
    return SystemFunction036(out, count) ? 0 : UNSUCCESSFUL;
}

#include "capi.h"
