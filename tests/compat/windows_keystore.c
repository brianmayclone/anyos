// SPDX-License-Identifier: MIT
// The software key storage provider with an imported public RSA key.
// PE32 and PE32+.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef unsigned char B;
typedef uintptr_t H;
#include "vector.h" // key (BCRYPT_RSAKEY_BLOB), hash, pkcs1, pss
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U NCryptEnumStorageProviders(U *, void **, U);
API U NCryptOpenStorageProvider(H *, const W *, U);
API U NCryptImportKey(H, H, const W *, void *, H *, const B *, U, U);
API U NCryptExportKey(H, H, const W *, void *, B *, U, U *, U);
API U NCryptGetProperty(H, const W *, void *, U, U *, U);
API U NCryptSetProperty(H, const W *, const void *, U, U);
API U NCryptVerifySignature(H, const void *, const B *, U, const B *, U, U);
API U NCryptSignHash(H, void *, const B *, U, B *, U, U *, U);
API U NCryptOpenKey(H, H *, const W *, U, U);
API U NCryptFreeObject(H);
API U NCryptFreeBuffer(void *);
API U BCryptOpenAlgorithmProvider(H *, const W *, const W *, U);
API U BCryptCloseAlgorithmProvider(H, U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define PUBLIC L"RSAPUBLICBLOB"

static int same(const void *a, const void *b, U n) {
    const B *x = a, *y = b;
    while (n--) if (*x++ != *y++) return 0;
    return 1;
}

void mainCRTStartup(void) {
    static B copy[2048];
    H provider = 0, id = 0, other = 0;
    U n = 0, value = 0;
    struct { W *name, *comment; } *list = NULL;
    CHECK(!NCryptEnumStorageProviders(&n, (void **)&list, 0) && n == 1 && list->name[0] == 'M');
    CHECK(!NCryptOpenStorageProvider(&provider, list->name, 0) && provider && !NCryptFreeBuffer(list));
    CHECK(NCryptOpenStorageProvider(&other, L"unknown", 0) == 0x80090013 && !other);
    CHECK(NCryptOpenKey(provider, &other, L"name", 0, 0) == 0x80090016);
    // Import, export and damaged blobs.
    CHECK(NCryptImportKey(provider, 0, PUBLIC, NULL, &id, key, sizeof key - 1, 0) == 0x80090005);
    CHECK(NCryptImportKey(provider, 0, L"RSAPRIVATEBLOB", NULL, &id, key, sizeof key, 0) == 0x80090029);
    CHECK(NCryptImportKey(1, 0, PUBLIC, NULL, &id, key, sizeof key, 0) == 0x80090026);
    CHECK(!NCryptImportKey(provider, 0, L"PUBLICBLOB", NULL, &id, key, sizeof key, 0) && id);
    CHECK(!NCryptExportKey(id, 0, PUBLIC, NULL, NULL, 0, &n, 0) && n == sizeof key);
    CHECK(NCryptExportKey(id, 0, PUBLIC, NULL, copy, n - 1, &n, 0) == 0x80090028);
    CHECK(!NCryptExportKey(id, 0, PUBLIC, NULL, copy, sizeof copy, &n, 0) && same(copy, key, sizeof key));
    // Properties.
    CHECK(!NCryptGetProperty(id, L"Length", &value, 4, &n, 0) && value == 2048 && n == 4);
    CHECK(!NCryptGetProperty(id, L"Algorithm Group", copy, 8, &n, 0) && n == 8 && same(copy, L"RSA", 8));
    CHECK(NCryptGetProperty(id, L"Own", &value, 4, &n, 0x40000000) == 0x80090011);
    B flag = 1;
    CHECK(!NCryptSetProperty(id, L"Own", &flag, 1, 0x40000000));
    flag = 7;
    CHECK(!NCryptSetProperty(id, L"Own", &flag, 1, 0x40000000));
    flag = 0;
    CHECK(!NCryptGetProperty(id, L"Own", &flag, 1, &n, 0x40000000) && n == 1 && flag == 7);
    // Signatures.
    struct { const W *name; U salt; } info = {L"SHA256", 32};
    CHECK(!NCryptVerifySignature(id, &info, hash, 32, pkcs1, sizeof pkcs1, 2));
    CHECK(!NCryptVerifySignature(id, &info, hash, 32, pss, sizeof pss, 8));
    CHECK(NCryptVerifySignature(id, &info, hash, 32, pss, sizeof pss, 2) == 0x80090006);
    CHECK(NCryptVerifySignature(id, &info, hash, 32, pkcs1, sizeof pkcs1 - 1, 2) == 0x80090006);
    B wrong[32];
    for (U i = 0; i < 32; ++i) wrong[i] = hash[i] ^ (i == 31);
    CHECK(NCryptVerifySignature(id, &info, wrong, 32, pkcs1, sizeof pkcs1, 2) == 0x80090006);
    CHECK(NCryptVerifySignature(id, &info, wrong, 32, pss, sizeof pss, 8) == 0x80090006);
    CHECK(NCryptVerifySignature(id, &info, hash, 20, pkcs1, sizeof pkcs1, 2) == 0x80090027);
    CHECK(NCryptVerifySignature(id, &info, hash, 32, pkcs1, sizeof pkcs1, 0) == 0x80090009);
    CHECK(NCryptVerifySignature(provider, &info, hash, 32, pkcs1, sizeof pkcs1, 2) == 0x80090026);
    CHECK(NCryptSignHash(id, &info, hash, 32, copy, sizeof copy, &n, 2) == 0x80090029);
    CHECK(!NCryptFreeObject(id) && NCryptFreeObject(id) == 0x80090026);
    CHECK(NCryptVerifySignature(id, &info, hash, 32, pkcs1, sizeof pkcs1, 2) == 0x80090026);
    CHECK(!NCryptFreeObject(provider) && NCryptFreeObject(provider) == 0x80090026);
    // The default provider also has a name.
    CHECK(!BCryptOpenAlgorithmProvider(&id, L"SHA256", L"Microsoft Primitive Provider", 0) && !BCryptCloseAlgorithmProvider(id, 0));
    CHECK(BCryptOpenAlgorithmProvider(&id, L"SHA256", L"unknown", 0) == 0xc0000225 && !id);
    ExitProcess(0);
}
