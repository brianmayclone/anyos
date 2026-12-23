// SPDX-License-Identifier: MIT
// Process-private Win64 algorithm and key handles. Only unpadded AES-CBC
// is supported. Never treat a request for an authenticated mode as CBC.
#pragma once

typedef struct {
    uintptr_t id;
    void *external;
    br_aes_ct_cbcdec_keys context;
} AesKey;
static AesKey aes_keys[32];

static void aes_clear(void *p, size_t n) {
    volatile uint8_t *bytes = p;
    while (n--) *bytes++ = 0;
}

u32 WIN(BCryptSetProperty, 20)
BCryptSetProperty(uintptr_t h, const u16 *name, const void *value, u32 length, u32 flags) {
    if (!name || !value || flags) return INVALID_PARAMETER;
    lock();
    Algorithm algorithm = algorithms[h & 31];
    int key = h && aes_keys[h & 31].id == h;
    int hash = h && hashes[h & (HASHES - 1)].id == h;
    unlock();
    if (!h || (!key && !hash && h != algorithm.id)) return INVALID_HANDLE;
    if (!key && (hash || algorithm.kind != AES)) return NOT_SUPPORTED;
    if (!equal(name, L"ChainingMode") || length != sizeof(L"ChainingModeCBC"))
        return NOT_SUPPORTED;
    for (u32 i = 0; i < length; ++i)
        if (((const uint8_t *)value)[i] != ((const uint8_t *)L"ChainingModeCBC")[i])
            return NOT_SUPPORTED;
    return 0;
}

u32 WIN(BCryptGenerateSymmetricKey, 28)
BCryptGenerateSymmetricKey(uintptr_t h, uintptr_t *out, void *object, u32 capacity,
                           const uint8_t *secret, u32 length, u32 flags) {
    if (!out) return INVALID_PARAMETER;
    *out = 0;
    if (!secret || flags || (!object && capacity)) return INVALID_PARAMETER;
    if (length != 16 && length != 24 && length != 32) return INVALID_PARAMETER;
    if (object && capacity < sizeof(br_aes_ct_cbcdec_keys)) return BUFFER_TOO_SMALL;
    lock();
    Algorithm a = algorithms[h & 31];
    if (!h || h != a.id || a.kind != AES) {
        unlock();
        return h && h == a.id ? NOT_SUPPORTED : INVALID_HANDLE;
    }
    for (u32 i = 0; i < 32; ++i) {
        AesKey *key = &aes_keys[i];
        if (key->id) continue;
        key->id = 0x53000000u | ((++generation & 0x1ffffu) << 5) | i;
        key->external = object;
        br_aes_ct_cbcdec_init(&key->context, secret, length);
        if (object) memset(object, 0, sizeof key->context);
        *out = key->id;
        unlock();
        return 0;
    }
    unlock();
    return NO_MEMORY;
}

u32 WIN(BCryptDestroyKey, 4) BCryptDestroyKey(uintptr_t h) {
    lock();
    AesKey *key = &aes_keys[h & 31];
    if (!h || key->id != h) {
        unlock();
        return INVALID_HANDLE;
    }
    if (key->external) aes_clear(key->external, sizeof key->context);
    aes_clear(key, sizeof *key);
    unlock();
    return 0;
}

u32 WIN(BCryptDecrypt, 40)
BCryptDecrypt(uintptr_t h, const uint8_t *input, u32 size, void *padding, uint8_t *iv,
              u32 iv_size, uint8_t *out, u32 capacity, u32 *written, u32 flags) {
    if (!written || (!input && size)) return INVALID_PARAMETER;
    if (padding || flags) return NOT_SUPPORTED;
    if (size % 16 || (!iv && iv_size) || (iv && iv_size != 16)) return INVALID_PARAMETER;
    lock();
    AesKey *key = &aes_keys[h & 31];
    if (!h || key->id != h) {
        unlock();
        return INVALID_HANDLE;
    }
    *written = size;
    if (!out || !size || capacity < size) {
        unlock();
        return out && capacity < size ? BUFFER_TOO_SMALL : 0;
    }
    br_aes_ct_cbcdec_keys context = key->context;
    unlock();
    uint8_t local_iv[16] = {0};
    if (out != input) memcpy(out, input, size);
    br_aes_ct_cbcdec_run(&context, iv ? iv : local_iv, out, size);
    aes_clear(&context, sizeof context);
    aes_clear(local_iv, sizeof local_iv);
    return 0;
}
