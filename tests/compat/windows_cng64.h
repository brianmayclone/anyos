// SPDX-License-Identifier: MIT
// Win64 applications may import the BCrypt entry points via ncrypt.dll.
API U BCryptSetProperty(Handle, const W *, const void *, U, U);
API U BCryptGenerateSymmetricKey(Handle, Handle *, void *, U, const Byte *, U, U);
API U BCryptDecrypt(Handle, const Byte *, U, void *, Byte *, U, Byte *, U, U *, U);
API U BCryptDestroyKey(Handle);
API U NCryptOpenKey(Handle, Handle *, const W *, U, U);
API U NCryptGetProperty(Handle, const W *, void *, U, U *, U);
API U NCryptDecrypt(Handle, const Byte *, U, void *, Byte *, U, U *, U);
API U NCryptSecretAgreement(Handle, Handle, Handle *, U);
API U NCryptDeriveKey(Handle, const W *, void *, Byte *, U, U *, U);
API U NCryptSignHash(Handle, void *, const Byte *, U, Byte *, U, U *, U);

static int test_cng64(void) {
    // NIST SP 800-38A, F.2.2, AES-128-CBC block 1.
    static const Byte secret[] = {0x2b,0x7e,0x15,0x16,0x28,0xae,0xd2,0xa6,
                                  0xab,0xf7,0x15,0x88,0x09,0xcf,0x4f,0x3c};
    static const Byte input[] = {0x76,0x49,0xab,0xac,0x81,0x19,0xb2,0x46,
                                 0xce,0xe9,0x8e,0x9b,0x12,0xe9,0x19,0x7d};
    static const Byte plain[] = {0x6b,0xc1,0xbe,0xe2,0x2e,0x40,0x9f,0x96,
                                 0xe9,0x3d,0x7e,0x11,0x73,0x93,0x17,0x2a};
    Byte iv[16], out[16] = {123}, object[512];
    Handle algorithm, key, storage = 77;
    U n = 456, bytes = 0;
    for (U i = 0; i < 16; ++i) iv[i] = (Byte)i;
    if (BCryptOpenAlgorithmProvider(&algorithm, L"AES", NULL, 0) ||
        BCryptSetProperty(algorithm, L"ChainingMode", L"ChainingModeGCM", 32, 0) != 0xc00000bb ||
        BCryptSetProperty(algorithm, L"ChainingMode", L"ChainingModeCBC", 32, 0) ||
        BCryptGetProperty(algorithm, L"ObjectLength", &bytes, 4, &n, 0) ||
        !bytes || bytes > sizeof object || n != 4 ||
        BCryptGenerateSymmetricKey(algorithm, &key, object, bytes, secret, 16, 0) ||
        BCryptCloseAlgorithmProvider(algorithm, 0)) return 220;
    if (NCryptOpenKey(key, &storage, L"test", 0, 0) != 0x80090026 || storage != 77 ||
        NCryptGetProperty(key, L"Name", out, 16, &n, 0) != 0x80090026 ||
        NCryptSecretAgreement(key, key, &storage, 0) != 0x80090026 || storage != 77 ||
        NCryptDeriveKey(key, L"HASH", NULL, out, 16, &n, 0) != 0x80090026 ||
        NCryptDecrypt(key, input, 16, NULL, out, 16, &n, 0) != 0x80090026 ||
        NCryptSignHash(key, NULL, input, 16, out, 16, &n, 0) != 0x80090026 ||
        out[0] != 123 || n != 4) return 221;
    if (BCryptDecrypt(key, input, 16, NULL, iv, 16, NULL, 0, &n, 0) || n != 16 ||
        BCryptDecrypt(key, input, 16, NULL, iv, 16, out, 15, &n, 0) != 0xc0000023 ||
        out[0] != 123 || iv[0] || BCryptDecrypt(key, input, 16, NULL, iv, 16, out, 16, &n, 0) ||
        n != 16 || BCryptDestroyKey(key) || BCryptDestroyKey(key) != 0xc0000008)
        return 222;
    for (U i = 0; i < 16; ++i)
        if (out[i] != plain[i] || iv[i] != input[i]) return 223;
    return 0;
}
