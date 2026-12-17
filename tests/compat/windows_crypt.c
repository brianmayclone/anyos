// Freestanding PE32 Signature metadata checks for authorized offline media.
// This fixture queries original images on disk. It makes no trust decision.
#include <stdint.h>
#include <stddef.h>
#include "windows_com.h"
#include "windows_registry.h"
typedef uint32_t U;
typedef uint16_t W;
typedef unsigned char Byte;
typedef struct {
    U bytes;
    Byte *data;
} Blob;
typedef struct {
    char *id;
    Blob params;
} Algorithm;
typedef struct {
    char *id;
    U count;
    Blob *values;
} Attribute;
typedef struct {
    U count;
    Attribute *list;
} Attributes;
typedef struct {
    U version;
    Blob issuer, serial;
    Algorithm digest, encryption;
    Blob signature;
    Attributes authenticated, unauthenticated;
} Signer;
#define API __declspec(dllimport) __stdcall
API U GetLastError(void);
API U GetFileAttributesW(const W *);
API U GetProcessHeap(void);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API int CryptQueryObject(U, const void *, U, U, U, U *, U *, U *, U *, U *, const void **);
API int CertCloseStore(U, U);
API int CryptMsgClose(U);
API int CryptMsgGetParam(U, U, U, void *, U *);
API U CryptMsgOpenToDecode(U, U, U, U, void *, void *);
API int CryptMsgUpdate(U, const Byte *, U, int);
API U CertNameToStrW(U, const Blob *, U, W *, U);
API U CoInitializeEx(void *, U);
API U CoGetApartmentType(int *, int *);
API void CoUninitialize(void);

static int check_signed(const W *path) {
    U store = 0, msg = 0, content = 0, format = 0, encoding = 0;
    const void *context = (void *)1;
    if (!CryptQueryObject(1, path, 1 << 10, 2, 0, &encoding, &content, &format, &store, &msg, &context) ||
        encoding != 0x10001 || content != 10 || format != 1 || context || !msg || !store)
        return 101;
    if (!CertCloseStore(store, 0) || CertCloseStore(store, 0))
        return 102;
    U n = 4, count = 0;
    if (!CryptMsgGetParam(msg, 5, 0, &count, &n) || count != 1 || !CryptMsgGetParam(msg, 11, 0, &count, &n) ||
        count != 2 || CryptMsgGetParam(msg, 12, 2, NULL, &n))
        return 103;
    if (!CryptMsgGetParam(msg, 6, 0, NULL, &n) || n < sizeof(Signer))
        return 104;
    U heap = GetProcessHeap();
    Signer *info = HeapAlloc(heap, 0, n);
    if (!info)
        return 105;
    info->version = 42;
    U short_size = n - 1;
    if (CryptMsgGetParam(msg, 6, 0, info, &short_size) || GetLastError() != 234 || short_size != n ||
        info->version != 42 || !CryptMsgGetParam(msg, 6, 0, info, &n) || info->version != 1 ||
        !info->signature.bytes || !info->digest.id || !info->issuer.bytes || !info->authenticated.count)
        return 106;
    W name[512];
    U length = CertNameToStrW(encoding, &info->issuer, 3, NULL, 0);
    if (length < 2 || length > 512 || CertNameToStrW(encoding, &info->issuer, 3, name, 512) != length ||
        !name[0] || name[length - 1])
        return 107;
    if (!HeapFree(heap, 0, info))
        return 108;

    if (!CryptMsgGetParam(msg, 10, 0, NULL, &n) || n < sizeof(Attributes))
        return 109;
    Attributes *attrs = HeapAlloc(heap, 0, n);
    if (!attrs || !CryptMsgGetParam(msg, 10, 0, attrs, &n) || !attrs->count || !attrs->list[0].id ||
        !attrs->list[0].count || !HeapFree(heap, 0, attrs))
        return 110;
    if (!CryptMsgGetParam(msg, 29, 0, NULL, &n) || !n)
        return 111;
    Blob bytes = {n, HeapAlloc(heap, 0, n)};
    if (!bytes.data || !CryptMsgGetParam(msg, 29, 0, bytes.data, &n) || !CryptMsgClose(msg) ||
        CryptMsgClose(msg))
        return 112;
    U clone = CryptMsgOpenToDecode(encoding, 0, 2, 0, NULL, NULL);
    if (!clone || !CryptMsgUpdate(clone, bytes.data, n, 1) || !CryptMsgGetParam(clone, 6, 0, NULL, &length) ||
        !CryptMsgClose(clone))
        return 113;
    if (!CryptQueryObject(2, &bytes, 1 << 8, 2, 0, NULL, NULL, NULL, NULL, &msg, NULL) || !CryptMsgClose(msg))
        return 114;
    bytes.bytes--;
    if (CryptQueryObject(2, &bytes, 1 << 8, 2, 0, NULL, NULL, NULL, NULL, &msg, NULL) || msg)
        return 115;
    return HeapFree(heap, 0, bytes.data) ? 0 : 116;
}

int mainCRTStartup(void) {
    int type, qualifier;
    if (CoGetApartmentType(&type, &qualifier) != 0x800401f0 || CoInitializeEx(NULL, 2) ||
        CoInitializeEx(NULL, 2) != 1 || CoInitializeEx(NULL, 0) != 0x80010106 ||
        CoGetApartmentType(&type, &qualifier) || type != 3 || qualifier)
        return 117;
    int com = test_com();
    if (com)
        return com;
    CoUninitialize();
    CoUninitialize();
    if (refs != 1)
        return 128;
    if (CoGetApartmentType(&type, &qualifier) != 0x800401f0)
        return 118;
    int inventory = test_inventory();
    if (inventory)
        return inventory;
    U msg = 1;
    if (CryptQueryObject(1, L"/system/bin/odt/checkcrypt.exe", 1 << 10, 2, 0, NULL, NULL, NULL, NULL, &msg,
                         NULL) ||
        msg || GetLastError() != 0x80092009)
        return 119;
    Byte indefinite[] = {0x30, 0x80, 0, 0};
    Blob malformed = {sizeof indefinite, indefinite};
    if (CryptQueryObject(2, &malformed, 1 << 8, 2, 0, NULL, NULL, NULL, NULL, &msg, NULL) || msg)
        return 120;
    int code = check_signed(L"/system/bin/odt/odt.exe");
    if (!code)
        code = check_signed(L"/system/bin/odt/setup.exe");
    if (!code && GetFileAttributesW(L"/system/bin/odt/setup64.exe") != UINT32_MAX)
        code = check_signed(L"/system/bin/odt/setup64.exe");
    return code;
}
