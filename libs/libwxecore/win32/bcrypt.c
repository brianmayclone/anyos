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

// Verification-only CryptoAPI contexts. Keep CAPI tokens independent of CNG
// and never open or create a persistent key container.
enum { RSA_FULL = 1, RSA_AES = 24, ALG_MD5 = 0x8003, ALG_SHA256 = 0x800c };
static struct { uintptr_t id; u32 type; } providers[32];
#ifndef _M_IX86
// MD5 is only available to legacy CryptoAPI callers. Authenticode and
// catalog verification continue to use their separate SHA-256 paths.
typedef struct {
    uintptr_t id;
    u32 alg, done;
    union { br_sha256_context sha256; br_md5_context md5; } context;
} LegacyHash;
static LegacyHash legacy[64];
#endif

static int capi_error(u32 code) {
    SetLastError(code);
    return 0;
}

int WIN(CryptAcquireContextW, 20)
CryptAcquireContextW(uintptr_t *out, const u16 *container, const u16 *name, u32 type, u32 flags) {
    if (!out) return capi_error(87);
    *out = 0;
    if (type != RSA_AES && type != RSA_FULL) return capi_error(0x80090014u);
    if (name && !equal(name, type == RSA_FULL ? L"Microsoft Base Cryptographic Provider v1.0"
                                              : L"Microsoft Enhanced RSA and AES Cryptographic Provider"))
        return capi_error(0x80090013u);
    if (container && *container) return capi_error(0x80090016u);
    if ((flags & ~0x40u) != 0xf0000000u) return capi_error(0x80090009u);
    lock();
    for (u32 i = 0; i < 32; i++) {
        if (providers[i].id) continue;
#ifdef _M_IX86
        uintptr_t h = 0x53400000u | ((++generation & 0x1ffffu) << 5) | i;
#else
        uintptr_t h = 0x5c10000000ULL | ((uintptr_t)++generation << 5 & 0x0fffffe0u) | i;
#endif
        providers[i].id = h;
        providers[i].type = type;
        unlock();
        *out = h;
        return 1;
    }
    unlock();
    return capi_error(8);
}

int WIN(CryptReleaseContext, 8) CryptReleaseContext(uintptr_t h, u32 flags) {
    if (flags) return capi_error(0x80090009u);
    lock();
    int valid = h && providers[h & 31].id == h;
    if (valid) providers[h & 31].id = 0;
    unlock();
    return valid ? 1 : capi_error(6);
}

#ifdef _M_IX86
int WIN(CryptGenRandom, 12) CryptGenRandom(uintptr_t h, u32 count, void *out) {
    lock();
    int valid = h && providers[h & 31].id == h;
    unlock();
    if (!valid)
        return capi_error(6);
    if (!out && count)
        return capi_error(87);
    return SystemFunction036(out, count) ? 1 : capi_error(31);
}
#else
int WIN(CryptCreateHash, 20)
CryptCreateHash(uintptr_t h, u32 alg, uintptr_t key, u32 flags, uintptr_t *out) {
    if (!out) return capi_error(87);
    *out = 0;
    if (flags) return capi_error(0x80090009u);
    if (alg != ALG_SHA256 && alg != ALG_MD5) return capi_error(0x80090008u);
    if (key) return capi_error(0x80090003u);
    lock();
    if (!h || providers[h & 31].id != h) {
        unlock();
        return capi_error(6);
    }
    if (providers[h & 31].type == RSA_FULL && alg != ALG_MD5) {
        unlock();
        return capi_error(0x80090008u);
    }
    for (u32 i = 0; i < 64; i++) {
        if (legacy[i].id) continue;
        uintptr_t id = 0x5c20000000ULL | ((uintptr_t)++generation << 6 & 0x0fffffc0u) | i;
        legacy[i].id = id;
        legacy[i].alg = alg;
        if (alg == ALG_MD5) br_md5_init(&legacy[i].context.md5);
        else br_sha256_init(&legacy[i].context.sha256);
        unlock();
        *out = id;
        return 1;
    }
    unlock();
    return capi_error(8);
}

int WIN(CryptHashData, 16) CryptHashData(uintptr_t h, const void *data, u32 size, u32 flags) {
    if (flags) return capi_error(0x80090009u);
    if (!data && size) return capi_error(87);
    lock();
    LegacyHash *hash = &legacy[h & 63];
    u32 err = !h || hash->id != h ? 6 : hash->done ? 0x8009000cu : 0;
    if (!err && size) {
        if (hash->alg == ALG_MD5) br_md5_update(&hash->context.md5, data, size);
        else br_sha256_update(&hash->context.sha256, data, size);
    }
    unlock();
    return err ? capi_error(err) : 1;
}

int WIN(CryptGetHashParam, 20)
CryptGetHashParam(uintptr_t h, u32 param, void *out, u32 *length, u32 flags) {
    if (!length) return capi_error(87);
    if (flags) return capi_error(0x80090009u);
    if (param != 1 && param != 2 && param != 4) return capi_error(0x8009000au);
    u32 capacity = out ? *length : 0;
    lock();
    LegacyHash *hash = &legacy[h & 63];
    if (!h || hash->id != h) {
        unlock();
        return capi_error(6);
    }
    u32 bytes = hash->alg == ALG_MD5 ? 16 : 32;
    u32 size = param == 2 ? bytes : 4;
    u32 value = param == 1 ? hash->alg : bytes;
    uint8_t digest[32];
    if (param == 2 && out && capacity >= size) {
        if (hash->alg == ALG_MD5) br_md5_out(&hash->context.md5, digest);
        else br_sha256_out(&hash->context.sha256, digest);
        hash->done = 1;
    }
    unlock();
    *length = size;
    if (!out) return 1;
    if (capacity < size) return capi_error(234);
    if (param == 2) memcpy(out, digest, size);
    else memcpy(out, &value, size);
    return 1;
}

int WIN(CryptDestroyHash, 4) CryptDestroyHash(uintptr_t h) {
    lock();
    LegacyHash *hash = &legacy[h & 63];
    int valid = h && hash->id == h;
    if (valid) memset(hash, 0, sizeof *hash);
    unlock();
    return valid ? 1 : capi_error(6);
}
#endif
