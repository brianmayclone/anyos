// SPDX-License-Identifier: MIT
IMPORT int CryptGenKey(HANDLE, DWORD, DWORD, HANDLE *);
IMPORT int CryptImportKey(HANDLE, const void *, DWORD, HANDLE, DWORD, HANDLE *);
IMPORT int CryptDestroyKey(HANDLE);
IMPORT int CryptExportKey(HANDLE, HANDLE, DWORD, DWORD, void *, DWORD *);

static int test_session_keys(void) {
    HANDLE provider = 0, key = 0;
    DWORD blob[11], size = 0;
    blob[0] = 0;
    if (!CryptAcquireContextA(&provider, 0, 0, 24, 0xf0000000) ||
        CryptGenKey(provider, 0x6610, 128u << 16, &key) || key ||
        !CryptGenKey(provider, 0x6610, 1, &key) || !key ||
        !CryptExportKey(key, 0, 8, 0, 0, &size) || size != sizeof blob)
        return 0;
    size--;
    if (CryptExportKey(key, 0, 8, 0, blob, &size) || GetLastError() != 234 ||
        size != sizeof blob || blob[0] ||
        !CryptExportKey(key, 0, 8, 0, blob, &size) ||
        blob[0] != 0x208 || blob[1] != 0x6610 || blob[2] != 32 ||
        !CryptDestroyKey(key) || CryptDestroyKey(key))
        return 0;
    DWORD copy[11];
    if (CryptImportKey(provider, blob, size - 1, 0, 1, &key) || key ||
        !CryptImportKey(provider, blob, size, 0, 1, &key) ||
        !CryptExportKey(key, 0, 8, 0, copy, &size) || size != sizeof copy ||
        !CryptDestroyKey(key))
        return 0;
    for (DWORD i = 0; i < 11; i++)
        if (copy[i] != blob[i]) return 0;
    // A standalone 2048-bit RSA public key, serialized in CryptoAPI byte order.
    static const DWORD public_blob[] = {
        0x206, 0xa400, 0x31415352, 2048, 65537,
        0x12d002d7, 0xa2caddf0, 0x1224e3f8, 0x27433614, 0xbe43a7c3, 0xa2a58785,
        0x093ef6f4, 0x814b474a, 0x86faa71e, 0xcecff320, 0x4c2b23d1, 0x6051bfde,
        0x22fa5e7e, 0x740ba56f, 0xd7f1b794, 0xcfb1cafc, 0xc8f8fe76, 0x457c6d2e,
        0x588cd340, 0x4c546a81, 0x67e5226d, 0x3bced46b, 0x21d4e4c2, 0xd17fe3ba,
        0x0b394b12, 0x2645aafb, 0x4b2eadb9, 0xca6b9014, 0xf8aa2132, 0x5e067663,
        0x0fd23d55, 0xd9b2625b, 0x3bdebf8b, 0xadd2792d, 0xf76ccec4, 0x1221efa9,
        0xdf743728, 0xd5127410, 0xda0cdeea, 0x3f658612, 0xdb1cb27f, 0xd08f5cd1,
        0xe96937c4, 0xa8be0615, 0xb21325aa, 0x83d242b3, 0xc4e51afa, 0xe91f4f13,
        0x94f13eda, 0x97278834, 0xf6289dbc, 0x865dbed6, 0x0c324c64, 0x114d8788,
        0x48e5ad66, 0xb8806f1d, 0x843614e3, 0xa1b90819, 0x0fd83f79, 0x38db6722,
        0x12758c30, 0x9f68b33a, 0x5de96f0a, 0xbe914f09,
    };
    HANDLE pub = 0;
    DWORD exported[69], length = sizeof exported;
    if (CryptImportKey(provider, public_blob, sizeof public_blob - 1, 0, 0, &pub) ||
        !CryptImportKey(provider, public_blob, sizeof public_blob, 0, 0, &pub) ||
        !CryptExportKey(pub, 0, 6, 0, exported, &length) || length != sizeof public_blob)
        return 0;
    for (DWORD i = 0; i < 69; i++)
        if (exported[i] != public_blob[i]) return 0;
    if (!CryptGenKey(provider, 0x6610, 1, &key) ||
        CryptExportKey(key, 0, 1, 0, exported, &length) ||
        !CryptExportKey(key, pub, 1, 0, 0, &length) || length != 268 ||
        !CryptExportKey(key, pub, 1, 0, exported, &length) ||
        exported[0] != 0x201 || exported[1] != 0x6610 || exported[2] != 0xa400 ||
        !CryptDestroyKey(key) || !CryptDestroyKey(pub))
        return 0;
    return CryptGenKey(provider, 0x660e, 0, &key) &&
           !CryptExportKey(key, 0, 8, 0, blob, &size) &&
           GetLastError() == 0x8009000bu &&
           CryptReleaseContext(provider, 0) && !CryptDestroyKey(key);
}
