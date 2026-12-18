// SPDX-License-Identifier: MIT
// CNG SHA-256 and RNG subsets for PE32 and PE32+. No provider fallback
// for named providers, keyed hashing, kernel dispatch or other algorithms.
#include "dispatcher.h"
#include <bearssl.h>

extern uint8_t __stdcall SystemFunction036(void *, u32);
extern void *memcpy(void *, const void *, size_t);
extern void *memset(void *, int, size_t);

enum {
    INVALID_HANDLE = 0xc0000008u,
    INVALID_PARAMETER = 0xc000000du,
    NO_MEMORY = 0xc0000017u,
    BUFFER_TOO_SMALL = 0xc0000023u,
    NOT_SUPPORTED = 0xc00000bbu,
    NOT_FOUND = 0xc0000225u,
    UNSUCCESSFUL = 0xc0000001u,
    REUSABLE = 0x20,
    SHA256 = 1,
    RNG = 2,
};

typedef struct {
    uintptr_t id;
    u32 kind, flags;
} Algorithm;

typedef struct {
    uintptr_t id;
    u32 reusable, done;
    uint8_t *external;
    br_sha256_context context;
} Hash;

static Algorithm algorithms[32];
static Hash hashes[64];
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

u32 WIN(BCryptOpenAlgorithmProvider, 16)
    BCryptOpenAlgorithmProvider(uintptr_t *out, const u16 *name, const u16 *provider, u32 flags) {
    if (!out)
        return INVALID_PARAMETER;
    *out = 0;
    if (!name || !*name)
        return INVALID_PARAMETER;
    u32 kind = equal(name, L"SHA256") ? SHA256 : equal(name, L"RNG") ? RNG : 0;
    if (!kind || provider)
        return NOT_FOUND;
    if (flags & ~(kind == SHA256 ? REUSABLE : 0u))
        return NOT_SUPPORTED;
    lock();
    for (u32 i = 0; i < 32; i++) {
        if (algorithms[i].id)
            continue;
        // Leave the PE32 kernel handle range (0x52000000..0x52000fff) clear.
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

u32 WIN(BCryptGetProperty, 24)
    BCryptGetProperty(uintptr_t h, const u16 *key, void *out, u32 size, u32 *required, u32 flags) {
    if (!required || !key || flags)
        return INVALID_PARAMETER;
    lock();
    Algorithm a = algorithms[h & 31];
    u32 kind = a.id == h ? a.kind : hashes[h & 63].id == h ? SHA256 : 0;
    unlock();
    if (!h || !kind)
        return INVALID_HANDLE;
    u32 value;
    const void *data = &value;
    u32 length = sizeof(value);
    if (equal(key, L"AlgorithmName")) {
        data = kind == SHA256 ? L"SHA256" : L"RNG";
        length = kind == SHA256 ? sizeof(L"SHA256") : sizeof(L"RNG");
    } else if (kind == SHA256 && equal(key, L"ObjectLength"))
        value = sizeof(br_sha256_context);
    else if (kind == SHA256 && equal(key, L"HashDigestLength"))
        value = 32;
    else if (kind == SHA256 && equal(key, L"HashBlockLength"))
        value = 64;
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

u32 WIN(BCryptCreateHash, 28)
    BCryptCreateHash(uintptr_t h, uintptr_t *out, uint8_t *object, u32 length,
                     const uint8_t *key, u32 key_length, u32 flags) {
    if (!out)
        return INVALID_PARAMETER;
    *out = 0;
    if ((flags & ~REUSABLE) || key || key_length)
        return NOT_SUPPORTED;
    if (!object && length)
        return INVALID_PARAMETER;
    if (object && length < sizeof(br_sha256_context))
        return BUFFER_TOO_SMALL;
    lock();
    Algorithm a = algorithms[h & 31];
    if (!h || a.id != h || a.kind != SHA256) {
        unlock();
        return INVALID_HANDLE;
    }
    for (u32 i = 0; i < 64; i++) {
        Hash *hash = &hashes[i];
        if (hash->id)
            continue;
        uintptr_t token = 0x52800000u | ((++generation & 0x1ffffu) << 6) | i;
        hash->id = token;
        hash->done = 0;
        hash->reusable = (flags | a.flags) & REUSABLE;
        hash->external = object;
        br_sha256_init(&hash->context);
        if (object)
            memcpy(object, &hash->context, sizeof hash->context);
        unlock();
        *out = token;
        return 0;
    }
    unlock();
    return NO_MEMORY;
}

// Copy through aligned storage when the caller supplied a byte buffer.
// The table owns the handle and lifecycle, not the caller's allocation.
u32 WIN(BCryptHashData, 16) BCryptHashData(uintptr_t h, const void *data, u32 count, u32 flags) {
    if ((!data && count) || flags)
        return INVALID_PARAMETER;
    lock();
    Hash *hash = &hashes[h & 63];
    if (!h || hash->id != h || hash->done) {
        unlock();
        return INVALID_HANDLE;
    }
    if (count) {
        if (hash->external)
            memcpy(&hash->context, hash->external, sizeof hash->context);
        br_sha256_update(&hash->context, data, count);
        if (hash->external)
            memcpy(hash->external, &hash->context, sizeof hash->context);
    }
    unlock();
    return 0;
}

u32 WIN(BCryptFinishHash, 16) BCryptFinishHash(uintptr_t h, void *out, u32 length, u32 flags) {
    if (!out || length != 32 || flags)
        return INVALID_PARAMETER;
    lock();
    Hash *hash = &hashes[h & 63];
    if (!h || hash->id != h || hash->done) {
        unlock();
        return INVALID_HANDLE;
    }
    if (hash->external)
        memcpy(&hash->context, hash->external, sizeof hash->context);
    br_sha256_out(&hash->context, out);
    if (hash->reusable) {
        br_sha256_init(&hash->context);
        if (hash->external)
            memcpy(hash->external, &hash->context, sizeof hash->context);
    } else
        hash->done = 1;
    unlock();
    return 0;
}

u32 WIN(BCryptDestroyHash, 4) BCryptDestroyHash(uintptr_t h) {
    lock();
    Hash *hash = &hashes[h & 63];
    if (!h || hash->id != h) {
        unlock();
        return INVALID_HANDLE;
    }
    if (hash->external)
        memset(hash->external, 0, sizeof hash->context);
    memset(hash, 0, sizeof *hash);
    unlock();
    return 0;
}

u32 WIN(BCryptGenRandom, 16) BCryptGenRandom(uintptr_t h, void *out, u32 count, u32 flags) {
    if (!out || (flags & ~3u))
        return INVALID_PARAMETER;
    if (flags & 2) { // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        if (h)
            return INVALID_PARAMETER;
    } else {
        lock();
        Algorithm a = algorithms[h & 31];
        unlock();
        if (!h || a.id != h || a.kind != RNG)
            return INVALID_HANDLE;
    }
    return SystemFunction036(out, count) ? 0 : UNSUCCESSFUL;
}
