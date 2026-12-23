// SPDX-License-Identifier: MIT
#pragma once
API U BCryptOpenAlgorithmProvider(Handle *, const W *, const W *, U);
API U BCryptCloseAlgorithmProvider(Handle, U);
API U BCryptCreateHash(Handle, Handle *, void *, U, const Byte *, U, U);
API U BCryptHashData(Handle, const void *, U, U);
API U BCryptFinishHash(Handle, Byte *, U, U);
API U BCryptDestroyHash(Handle);
API U BCryptGetProperty(Handle, const W *, void *, U, U *, U);
API U BCryptGenRandom(Handle, Byte *, U, U);

static int test_bcrypt(void) {
    static const Byte abc[32] = {0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea,
                                 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23,
                                 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c,
                                 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad};
    static const Byte empty[32] = {0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14,
                                    0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f, 0xb9, 0x24,
                                    0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c,
                                    0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52, 0xb8, 0x55};
    Handle provider, hash, second;
    U size, n;
    Byte object[256], digest[32];
    if (!BCryptOpenAlgorithmProvider(&provider, L"unknown provider", NULL, 0) || provider ||
        !BCryptOpenAlgorithmProvider(&provider, L"SHA256", NULL, 8) || provider ||
        BCryptOpenAlgorithmProvider(&provider, L"SHA256", NULL, 0) || !provider)
        return 202;
    if (provider >= 0x52000000u && provider < 0x52004000u)
        return 202; // Must not alias a kernel file or synchronization handle.
    if (BCryptGetProperty(provider, L"ObjectLength", NULL, 0, &n, 0) || n != 4 ||
        BCryptGetProperty(provider, L"ObjectLength", &size, 1, &n, 0) != 0xc0000023 || n != 4 ||
        BCryptGetProperty(provider, L"ObjectLength", &size, 4, &n, 0) || !size || size >= sizeof object ||
        BCryptCreateHash(provider, &hash, object + 1, size - 1, NULL, 0, 0) != 0xc0000023 ||
        BCryptCreateHash(provider, &hash, object + 1, size, NULL, 0, 0x20) || !hash ||
        BCryptCreateHash(provider, &second, NULL, 0, NULL, 0, 0) || hash == second)
        return 203;
    if (BCryptGetProperty(hash, L"HashDigestLength", &size, 4, &n, 0) || size != 32 ||
        BCryptHashData(hash, "a", 1, 0) || BCryptHashData(hash, "bc", 2, 0) ||
        !BCryptFinishHash(hash, digest, 31, 0) || BCryptFinishHash(hash, digest, 32, 0))
        return 204;
    for (U i = 0; i < 32; i++)
        if (digest[i] != abc[i])
            return 205;
    if (BCryptFinishHash(hash, digest, 32, 0))
        return 206;
    for (U i = 0; i < 32; i++)
        if (digest[i] != empty[i])
            return 207;
    if (BCryptFinishHash(second, digest, 32, 0) || !BCryptHashData(second, "a", 1, 0) ||
        BCryptDestroyHash(second) || !BCryptDestroyHash(second) || BCryptDestroyHash(hash) ||
        BCryptCloseAlgorithmProvider(provider, 0) || !BCryptCloseAlgorithmProvider(provider, 0))
        return 208;
    if (!BCryptGenRandom(0, digest, 32, 0) || BCryptOpenAlgorithmProvider(&provider, L"RNG", NULL, 0))
        return 209;
    U a = BCryptGenRandom(provider, digest, 32, 0);
    U b = BCryptGenRandom(0, object, 32, 2);
    // BCRYPT_RNG_ALG_HANDLE is a predefined algorithm, not an open provider.
    U c = BCryptGenRandom(0x81, object + 32, 32, 0);
    if ((c && c != 0xc0000001) || !BCryptCloseAlgorithmProvider(0x81, 0) ||
        BCryptGenRandom(0x81, object, 32, 2) != 0xc000000d ||
        BCryptGenRandom(0x82, object, 32, 0) != 0xc0000008)
        return 212;
    if (!b && !c) {
        U i = 0;
        while (i < 32 && object[i] == object[i + 32])
            ++i;
        if (i == 32)
            return 213;
    }
    // Systems without a strong entropy source must fail explicitly.
    if ((a && a != 0xc0000001) || (b && b != 0xc0000001) || BCryptCloseAlgorithmProvider(provider, 0))
        return 210;
    if (!a && !b) {
        U i = 0;
        while (i < 32 && object[i] == digest[i])
            i++;
        if (i == 32)
            return 211;
    }
    return 0;
}
