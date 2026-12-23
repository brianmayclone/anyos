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

API U BCryptHash(Handle, const Byte *, U, const void *, U, Byte *, U);
API U BCryptDuplicateHash(Handle, Handle *, void *, U, U);
API U BCryptDeriveKeyPBKDF2(Handle, const Byte *, U, const Byte *, U, uint64_t, Byte *, U, U);

// First bytes of the digest, of HMAC with a short and with a 150 byte key,
// and the last bytes of a 100 byte PBKDF2 result, computed with Python.
static const struct {
    W name[8];
    U plain, keyed, size;
    Byte digest[8], mac[8], mac_long[8], derived[8];
} digest_vectors[] = {
    {L"MD5", 0x21, 0x91, 16,
     {0xd0, 0x3c, 0xb6, 0x59, 0xcb, 0xf9, 0x19, 0x2d},
     {0x75, 0x0c, 0x78, 0x3e, 0x6a, 0xb0, 0xb5, 0x03},
     {0x5e, 0x26, 0xd6, 0x85, 0xce, 0xfb, 0x4e, 0xee},
     {0xff, 0xfc, 0xf7, 0xed, 0x93, 0xbb, 0x79, 0x3b}},
    {L"SHA1", 0x31, 0xa1, 20,
     {0x8f, 0x82, 0x03, 0x94, 0xf9, 0x53, 0x35, 0x18},
     {0xef, 0xfc, 0xdf, 0x6a, 0xe5, 0xeb, 0x2f, 0xa2},
     {0x91, 0x53, 0x59, 0xfa, 0x48, 0x8b, 0x65, 0xf7},
     {0x91, 0x12, 0xf6, 0xe7, 0xf2, 0x05, 0xb7, 0xf3}},
    {L"SHA256", 0x41, 0xb1, 32,
     {0xb3, 0x81, 0xe7, 0xfe, 0xc6, 0x53, 0xfc, 0x3a},
     {0x5b, 0xdc, 0xc1, 0x46, 0xbf, 0x60, 0x75, 0x4e},
     {0x2f, 0x65, 0x32, 0x2b, 0x2d, 0xe2, 0xcb, 0x3e},
     {0xb5, 0x2a, 0x7c, 0x20, 0x60, 0xc3, 0x74, 0x9b}},
    {L"SHA384", 0x51, 0xc1, 48,
     {0x1a, 0xb7, 0xb3, 0x5f, 0xf8, 0x28, 0x05, 0x4a},
     {0xaf, 0x45, 0xd2, 0xe3, 0x76, 0x48, 0x40, 0x31},
     {0x78, 0x2d, 0xf6, 0x63, 0x85, 0x1e, 0x60, 0x48},
     {0x19, 0x01, 0x16, 0xbe, 0xa3, 0x89, 0xef, 0xcb}},
    {L"SHA512", 0x61, 0xd1, 64,
     {0xa3, 0xad, 0xca, 0x3c, 0x9c, 0x1e, 0x45, 0xb3},
     {0x16, 0x4b, 0x7a, 0x7b, 0xfc, 0xf8, 0x19, 0xe2},
     {0x87, 0x98, 0xef, 0x3f, 0x80, 0xb0, 0x2a, 0x48},
     {0x80, 0x36, 0x2c, 0x0e, 0xe2, 0x8a, 0xa3, 0x40}},
};
static int same8(const Byte *a, const Byte *b) {
    for (U i = 0; i < 8; ++i) if (a[i] != b[i]) return 0;
    return 1;
}
static int test_digests(void) {
    static const char text[] = "what do ya want for nothing?";
    enum { LENGTH = sizeof text - 1 };
    Byte out[100], key[150];
    for (U i = 0; i < sizeof key; ++i) key[i] = 'k';
    for (U i = 0; i < sizeof digest_vectors / sizeof *digest_vectors; ++i) {
        U size = digest_vectors[i].size;
        Handle alg, hash, copy;
        if (BCryptHash(digest_vectors[i].plain, 0, 0, text, LENGTH, out, size) ||
            !same8(out, digest_vectors[i].digest) ||
            BCryptHash(digest_vectors[i].plain, 0, 0, text, LENGTH, out, size - 1) != 0xc000000d ||
            BCryptHash(digest_vectors[i].keyed, (const Byte *)"Jefe", 4, text, LENGTH, out, size) ||
            !same8(out, digest_vectors[i].mac) ||
            BCryptHash(digest_vectors[i].keyed, key, sizeof key, text, LENGTH, out, size) ||
            !same8(out, digest_vectors[i].mac_long))
            return 221;
        if (BCryptDeriveKeyPBKDF2(digest_vectors[i].keyed, (const Byte *)"password", 8, (const Byte *)"salt", 4,
                                  3, out, 100, 0) || !same8(out + 92, digest_vectors[i].derived) ||
            BCryptDeriveKeyPBKDF2(digest_vectors[i].keyed, 0, 0, 0, 0, 0, out, 100, 0) != 0xc000000d)
            return 222;
        // A copy taken in the middle continues on its own. A reusable
        // object starts again with the same key.
        if (BCryptOpenAlgorithmProvider(&alg, digest_vectors[i].name, 0, 0x28) ||
            BCryptCreateHash(alg, &hash, 0, 0, (const Byte *)"Jefe", 4, 0x20) ||
            BCryptHashData(hash, text, 10, 0) || BCryptDuplicateHash(hash, &copy, 0, 0, 0) ||
            BCryptHashData(hash, "x", 1, 0) || BCryptHashData(copy, text + 10, LENGTH - 10, 0) ||
            BCryptFinishHash(copy, out, size, 0) || !same8(out, digest_vectors[i].mac) ||
            BCryptFinishHash(hash, out, size, 0) || same8(out, digest_vectors[i].mac) ||
            BCryptHashData(hash, text, LENGTH, 0) || BCryptFinishHash(hash, out, size, 0) ||
            !same8(out, digest_vectors[i].mac) || BCryptDestroyHash(hash) || BCryptDestroyHash(copy) ||
            BCryptCloseAlgorithmProvider(alg, 0))
            return 223;
    }
    return 0;
}

static int test_bcrypt(void) {
    int failed = test_digests();
    if (failed) return failed;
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
        !BCryptOpenAlgorithmProvider(&provider, L"SHA256", NULL, 1) || provider ||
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
