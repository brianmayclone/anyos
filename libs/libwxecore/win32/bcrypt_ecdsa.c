// SPDX-License-Identifier: MIT
// ECDSA with the curves P-256, P-384 and P-521 for PE32 and PE32+. Keys
// belong to the process. A signature is r and s, each as long as the order.
// Calls with an RSA key go on to bcrypt_rsa.c.
#include "dispatcher.h"
#include "bcrypt_ecdsa.h"
#include "bcrypt_rsa.h"
#include <bearssl.h>

extern uint8_t __stdcall SystemFunction036(void *, u32);
extern void *memcpy(void *, const void *, size_t);

enum {
    INVALID_HANDLE = 0xc0000008u,
    INVALID_PARAMETER = 0xc000000du,
    NO_MEMORY = 0xc0000017u,
    BUFFER_TOO_SMALL = 0xc0000023u,
    NOT_SUPPORTED = 0xc00000bbu,
    INVALID_BUFFER_SIZE = 0xc0000206u,
    INVALID_SIGNATURE = 0xc000a000u,
    UNSUCCESSFUL = 0xc0000001u,
    NO_KEY_VALIDATION = 8,
    KEYS = 64,
    PART = 66, // bytes of the longest coordinate
};
static const u16 *const public_blob = L"ECCPUBLICBLOB", *const private_blob = L"ECCPRIVATEBLOB";
const u16 *const wxe_ecdsa_names[ECDSA_CURVES] = {L"ECDSA_P256", L"ECDSA_P384", L"ECDSA_P521"};

// The magic of a public key, the one of a private key follows it.
static const struct {
    u32 bits, bytes, magic;
    int id;
    const br_hash_class *hash;
} curves[ECDSA_CURVES] = {
    {256, 32, 0x31534345, BR_EC_secp256r1, &br_sha256_vtable},
    {384, 48, 0x33534345, BR_EC_secp384r1, &br_sha384_vtable},
    {521, 66, 0x35534345, BR_EC_secp521r1, &br_sha512_vtable},
};

typedef struct {
    uintptr_t id;
    u32 curve, ready, secret; // usable, with a private part
    uint8_t point[1 + 2 * PART], d[PART];
} Key;
static Key keys[KEYS];
static u32 generation;
static uint8_t busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }
static void wipe(void *p, size_t n) {
    volatile uint8_t *bytes = p;
    while (n--) *bytes++ = 0;
}
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

u32 wxe_ecdsa_bits(u32 curve) { return curves[curve].bits; }

static int get(uintptr_t id, Key *out) {
    lock();
    const Key *key = &keys[id & (KEYS - 1)];
    int found = id && key->id == id;
    if (found) memcpy(out, key, sizeof *out);
    unlock();
    return found;
}
static u32 put(Key *key, uintptr_t *out) {
    lock();
    for (u32 i = 0; i < KEYS; ++i) {
        if (keys[i].id) continue;
        // Behind the handles of bcrypt.c.
        key->id = 0x53400000u | ((++generation & 0xffffu) << 6) | i;
        memcpy(&keys[i], key, sizeof *key);
        unlock();
        *out = key->id;
        return 0;
    }
    unlock();
    return NO_MEMORY;
}
int wxe_ecdsa_key_curve(uintptr_t id) {
    lock();
    const Key *key = &keys[id & (KEYS - 1)];
    int curve = id && key->id == id ? (int)key->curve : -1;
    unlock();
    return curve;
}
int wxe_ecdsa_destroy(uintptr_t id) {
    lock();
    Key *key = &keys[id & (KEYS - 1)];
    int found = id && key->id == id;
    if (found) wipe(key, sizeof *key);
    unlock();
    return found;
}

static br_ec_private_key secret_of(Key *key) {
    return (br_ec_private_key){curves[key->curve].id, key->d, curves[key->curve].bytes};
}
static int public_part(Key *key, uint8_t *point) {
    br_ec_private_key sk = secret_of(key);
    br_ec_public_key pk;
    return br_ec_compute_pub(&br_ec_prime_i31, &pk, point, &sk) == 1 + 2 * curves[key->curve].bytes;
}

static u32 algorithm_curve(uintptr_t algorithm, u32 *curve) {
    int found = wxe_bcrypt_curve(algorithm);
    if (found < 0) return found == -1 ? INVALID_HANDLE : NOT_SUPPORTED;
    *curve = (u32)found;
    return 0;
}

u32 WIN(BCryptGenerateKeyPair, 16)
BCryptGenerateKeyPair(uintptr_t algorithm, uintptr_t *out, u32 bits, u32 flags) {
    if (!out) return INVALID_PARAMETER;
    *out = 0;
    Key key = {0};
    u32 status = algorithm_curve(algorithm, &key.curve);
    if (status) return status;
    if (flags || bits != curves[key.curve].bits) return INVALID_PARAMETER;
    return put(&key, out);
}

// The key comes into being here.
u32 WIN(BCryptFinalizeKeyPair, 8) BCryptFinalizeKeyPair(uintptr_t id, u32 flags) {
    if (flags) return INVALID_PARAMETER;
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    if (key.ready) return INVALID_PARAMETER;
    uint8_t seed[64];
    br_hmac_drbg_context random;
    u32 status = SystemFunction036(seed, sizeof seed) ? 0 : UNSUCCESSFUL;
    if (!status) {
        br_ec_private_key sk;
        br_hmac_drbg_init(&random, &br_sha512_vtable, seed, sizeof seed);
        if (br_ec_keygen(&random.vtable, &br_ec_prime_i31, &sk, key.d, curves[key.curve].id) !=
                curves[key.curve].bytes || !public_part(&key, key.point))
            status = UNSUCCESSFUL;
        key.ready = key.secret = 1;
    }
    if (!status) {
        lock();
        Key *stored = &keys[id & (KEYS - 1)];
        if (stored->id != id) status = INVALID_HANDLE;
        else if (stored->ready) status = INVALID_PARAMETER;
        else memcpy(stored, &key, sizeof key);
        unlock();
    }
    wipe(seed, sizeof seed);
    wipe(&random, sizeof random);
    wipe(&key, sizeof key);
    return status;
}

u32 WIN(BCryptExportKey, 28)
BCryptExportKey(uintptr_t id, uintptr_t wrapping, const u16 *type, uint8_t *out, u32 capacity,
                u32 *written, u32 flags) {
    if (!type || !written || flags) return INVALID_PARAMETER;
    if (wxe_rsa_bits(id)) return wrapping ? NOT_SUPPORTED : wxe_rsa_export(id, type, out, capacity, written);
    int secret = same(type, private_blob);
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    u32 n = curves[key.curve].bytes, size = 8 + (secret ? 3 : 2) * n, status = 0;
    if (wrapping || (!secret && !same(type, public_blob))) status = NOT_SUPPORTED;
    else if (!key.ready) status = INVALID_HANDLE;
    else if (secret && !key.secret) status = INVALID_PARAMETER;
    else {
        *written = size;
        if (out && capacity < size) status = BUFFER_TOO_SMALL;
        else if (out) {
            u32 head[2] = {curves[key.curve].magic + (secret ? 0x01000000u : 0), n};
            memcpy(out, head, 8);
            memcpy(out + 8, key.point + 1, 2 * n);
            if (secret) memcpy(out + 8 + 2 * n, key.d, n);
        }
    }
    wipe(&key, sizeof key);
    return status;
}

// An imported key is complete. Its point has to lie on the curve, and a
// private part has to belong to it.
u32 WIN(BCryptImportKeyPair, 28)
BCryptImportKeyPair(uintptr_t algorithm, uintptr_t wrapping, const u16 *type, uintptr_t *out,
                    const uint8_t *blob, u32 size, u32 flags) {
    if (!out) return INVALID_PARAMETER;
    *out = 0;
    if (!type || !blob || wrapping || (flags & ~NO_KEY_VALIDATION)) return INVALID_PARAMETER;
    if (wxe_bcrypt_is_rsa(algorithm)) return wxe_rsa_import(type, out, blob, size);
    Key key = {0};
    u32 status = algorithm_curve(algorithm, &key.curve), head[2];
    if (status) return status;
    key.secret = same(type, private_blob);
    if (!key.secret && !same(type, public_blob)) return NOT_SUPPORTED;
    u32 n = curves[key.curve].bytes;
    if (size != 8 + (key.secret ? 3 : 2) * n) return INVALID_BUFFER_SIZE;
    memcpy(head, blob, 8);
    if (head[0] != curves[key.curve].magic + (key.secret ? 0x01000000u : 0) || head[1] != n)
        return INVALID_PARAMETER;
    static const uint8_t one = 1;
    uint8_t check[1 + 2 * PART];
    key.point[0] = 4;
    memcpy(key.point + 1, blob + 8, 2 * n);
    memcpy(check, key.point, sizeof check);
    int valid = br_ec_prime_i31.mul(check, 1 + 2 * n, &one, 1, curves[key.curve].id) != 0;
    if (valid && key.secret) {
        memcpy(key.d, blob + 8 + 2 * n, n);
        valid = public_part(&key, check);
        for (u32 i = 0; valid && i < 1 + 2 * n; ++i) valid = check[i] == key.point[i];
    }
    key.ready = 1;
    status = valid ? put(&key, out) : INVALID_PARAMETER;
    wipe(&key, sizeof key);
    return status;
}

// Only the leading bits of a longer hash count, a shorter one is a smaller
// number. BearSSL wants the length of a digest.
u32 WIN(BCryptSignHash, 32)
BCryptSignHash(uintptr_t id, const void *padding, const uint8_t *hash, u32 length, uint8_t *out,
               u32 capacity, u32 *written, u32 flags) {
    if (wxe_rsa_bits(id)) return NOT_SUPPORTED; // public keys only
    if (!written || padding || flags || !hash || !length) return INVALID_PARAMETER;
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    u32 size = 2 * curves[key.curve].bytes, status = 0;
    if (!key.ready) status = INVALID_HANDLE;
    else if (!key.secret) status = INVALID_PARAMETER;
    else {
        *written = size;
        if (out && capacity < size) status = BUFFER_TOO_SMALL;
        else if (out) {
            uint8_t value[64] = {0};
            u32 digest = key.curve == 0 ? 32 : key.curve == 1 ? 48 : 64;
            if (length > digest && digest == 64) status = NOT_SUPPORTED;
            else {
                u32 used = length < digest ? length : digest;
                memcpy(value + digest - used, hash, used);
                br_ec_private_key sk = secret_of(&key);
                if (br_ecdsa_i31_sign_raw(&br_ec_prime_i31, curves[key.curve].hash, value, &sk, out) != size)
                    status = UNSUCCESSFUL;
            }
        }
    }
    wipe(&key, sizeof key);
    return status;
}

u32 WIN(BCryptVerifySignature, 28)
BCryptVerifySignature(uintptr_t id, const void *padding, const uint8_t *hash, u32 length,
                      const uint8_t *signature, u32 size, u32 flags) {
    if (!hash || !length || !signature || !size) return INVALID_PARAMETER;
    if (wxe_rsa_bits(id)) return wxe_rsa_verify(id, padding, hash, length, signature, size, flags);
    if (padding || flags) return INVALID_PARAMETER;
    Key key;
    if (!get(id, &key)) return INVALID_HANDLE;
    u32 n = curves[key.curve].bytes, status;
    if (!key.ready) status = INVALID_HANDLE;
    else {
        br_ec_public_key pk = {curves[key.curve].id, key.point, 1 + 2 * n};
        status = size == 2 * n &&
                 br_ecdsa_i31_vrfy_raw(&br_ec_prime_i31, hash, length, &pk, signature, size) == 1
                     ? 0 : INVALID_SIGNATURE;
    }
    wipe(&key, sizeof key);
    return status;
}
