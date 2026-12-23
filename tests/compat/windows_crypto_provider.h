// SPDX-License-Identifier: MIT
// Known answers for CryptoAPI ciphers and HMAC, and a signature round trip.
IMPORT int CryptEncrypt(HANDLE, HANDLE, int, DWORD, unsigned char *, DWORD *, DWORD);
IMPORT int CryptDecrypt(HANDLE, HANDLE, int, DWORD, unsigned char *, DWORD *);
IMPORT int CryptSetKeyParam(HANDLE, DWORD, const unsigned char *, DWORD);
IMPORT int CryptSetHashParam(HANDLE, DWORD, const unsigned char *, DWORD);
IMPORT int CryptGetUserKey(HANDLE, DWORD, HANDLE *);
IMPORT int CryptSignHashW(HANDLE, DWORD, const void *, DWORD, unsigned char *, DWORD *);
IMPORT int CryptVerifySignatureW(HANDLE, const unsigned char *, DWORD, HANDLE, const void *, DWORD);
#ifndef PROVIDER_HASH
IMPORT int CryptCreateHash(HANDLE, DWORD, HANDLE, DWORD, HANDLE *);
IMPORT int CryptHashData(HANDLE, const void *, DWORD, DWORD);
IMPORT int CryptGetHashParam(HANDLE, DWORD, void *, DWORD *, DWORD);
IMPORT int CryptDestroyHash(HANDLE);
#endif

static int crypto_same(const unsigned char *a, const unsigned char *b, DWORD n) {
    while (n--) if (a[n] != b[n]) return 0;
    return 1;
}
// Returns 0, or the number of the step that failed.
static int test_crypto_provider(void) {
    static const unsigned char text[] = "anyOS crypto test";
    static const struct { DWORD alg, mode, key, size; unsigned char iv[16], expected[32]; } ciphers[] = {
        {0x660e, 1, 16, 32, {16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31},
         {0x60,0x9b,0xcc,0x5f,0x4b,0xca,0x19,0xf9,0x47,0xcd,0xe8,0x9e,0x54,0xa9,0x26,0xd0,
          0xab,0x57,0x92,0xc1,0x03,0xb6,0xf4,0xa6,0xde,0x8e,0x44,0x2b,0x3e,0x4e,0x66,0xe6}},
        {0x660e, 2, 16, 32, {0},
         {0x08,0x77,0xbd,0x7d,0x05,0x25,0x42,0x32,0xe8,0x91,0x8e,0x45,0x99,0xca,0x53,0xe2,
          0x0f,0x84,0x68,0x3d,0x64,0x8d,0xf0,0x7d,0xe5,0xb6,0x4d,0x0c,0xae,0x64,0x8f,0x1a}},
        {0x6603, 1, 24, 24, {16,17,18,19,20,21,22,23},
         {0x7f,0xda,0x8b,0x87,0x27,0x09,0xa1,0xa3,0xd3,0x76,0x63,0x4a,0x1c,0xca,0x60,0x5f,
          0xf8,0x54,0x79,0x92,0x99,0xb5,0x33,0x40}},
    };
    static const unsigned char des[24] = {
        0x01,0x23,0x45,0x67,0x89,0xab,0xcd,0xef,0x23,0x45,0x67,0x89,0xab,0xcd,0xef,0x01,
        0x45,0x67,0x89,0xab,0xcd,0xef,0x01,0x23};
    static const unsigned char mac[20] = {0x2a,0x29,0x85,0x40,0x23,0xba,0x2e,0xf1,0x49,0x0f,
                                          0x8c,0xd8,0x97,0xa8,0xcc,0x6b,0x55,0x7b,0x2a,0x12};
    HANDLE provider = 0, key = 0, hash = 0, pub = 0;
    DWORD blob[3 + 6], size;
    unsigned char data[64], *bytes = (unsigned char *)(blob + 3);
    if (!CryptAcquireContextA(&provider, 0, 0, 24, 0xf0000000)) return 1;
    for (DWORD c = 0; c < 3; ++c) {
        blob[0] = 0x208; blob[1] = ciphers[c].alg; blob[2] = ciphers[c].key;
        for (DWORD i = 0; i < 24; ++i) bytes[i] = ciphers[c].alg == 0x6603 ? des[i] : (unsigned char)i;
        if (!CryptImportKey(provider, blob, 12 + ciphers[c].key, 0, 0, &key) ||
            !CryptSetKeyParam(key, 4, (const unsigned char *)&ciphers[c].mode, 0) ||
            !CryptSetKeyParam(key, 1, ciphers[c].iv, 0)) return 2;
        for (DWORD i = 0; i < 17; ++i) data[i] = text[i];
        size = 17;
        if (CryptEncrypt(key, 0, 1, 0, data, &size, 17) || GetLastError() != 234 || size != ciphers[c].size) return 3;
        size = 17;
        if (!CryptEncrypt(key, 0, 1, 0, data, &size, sizeof data) || size != ciphers[c].size ||
            !crypto_same(data, ciphers[c].expected, size)) return 4;
        if (!CryptDecrypt(key, 0, 1, 0, data, &size) || size != 17 || !crypto_same(data, text, 17)) return 5;
        if (!CryptDestroyKey(key)) return 6;
    }
    struct { DWORD alg; const void *inner; DWORD inner_size; const void *outer; DWORD outer_size; } info = {0x8004, 0, 0, 0, 0};
    blob[0] = 0x208; blob[1] = 0x660e; blob[2] = 16;
    for (DWORD i = 0; i < 16; ++i) bytes[i] = (unsigned char)i;
    size = 20;
    if (!CryptImportKey(provider, blob, 28, 0, 0, &key) || !CryptCreateHash(provider, 0x8009, key, 0, &hash) ||
        !CryptSetHashParam(hash, 5, (const unsigned char *)&info, 0) || !CryptHashData(hash, "abc", 3, 0) ||
        !CryptGetHashParam(hash, 2, data, &size, 0) || !crypto_same(data, mac, 20)) return 7;
    CryptDestroyHash(hash);
    CryptDestroyKey(key);

    static unsigned char signature[128];
    static DWORD public_blob[64];
    if (CryptGetUserKey(provider, 2, &key) || GetLastError() != 0x8009000du) return 8;
    if (!CryptGenKey(provider, 2, 1024u << 16, &key)) return 9;
    size = sizeof public_blob;
    if (CryptExportKey(key, 0, 7, 0, 0, &size) || GetLastError() != 0x8009000bu ||
        !CryptExportKey(key, 0, 6, 0, public_blob, &size) || size != 148 || public_blob[1] != 0x2400 ||
        !CryptImportKey(provider, public_blob, size, 0, 0, &pub)) return 10;
    if (!CryptCreateHash(provider, 0x8004, 0, 0, &hash) || !CryptHashData(hash, "abc", 3, 0)) return 11;
    size = sizeof signature;
    if (!CryptSignHashW(hash, 2, 0, 0, signature, &size) || size != 128 ||
        !CryptVerifySignatureW(hash, signature, size, pub, 0, 0)) return 12;
    signature[5] ^= 1;
    if (CryptVerifySignatureW(hash, signature, size, pub, 0, 0) || GetLastError() != 0x80090006u) return 13;
    if (!CryptReleaseContext(provider, 0) || CryptDestroyKey(pub)) return 14;
    return 0;
}
