// SPDX-License-Identifier: MIT
// Certificate queries, properties, names, object identifiers and decoders,
// checked with the first certificate of the ROOT store. PE32 and PE32+.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef unsigned char B;
typedef uintptr_t H;
typedef struct { U n; B *p; } Blob;
typedef struct { U encoding; B *data; U size; const void *info; H store; } Context;
typedef struct { U size; const char *id; const W *name; U group, value; Blob extra; const W *hash, *key; } Oid;
typedef struct { const char *id; U critical; Blob value; } Extension;
typedef struct { U n; const char **ids; } Usage;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetLastError(void);
API H CertOpenStore(H, U, H, U, const void *);
API int CertCloseStore(H, U);
API int CertDeleteCertificateFromStore(const Context *);
API const Context *CertEnumCertificatesInStore(H, const Context *);
API int CertFreeCertificateContext(const Context *);
API int CryptQueryObject(U, const void *, U, U, U, U *, U *, U *, H *, H *, const void **);
API int CertGetCertificateContextProperty(const Context *, U, void *, U *);
API U CertGetNameStringW(const Context *, U, U, const void *, W *, U);
API U CertGetNameStringA(const Context *, U, U, const void *, char *, U);
API int CertVerifyTimeValidity(const U *, const void *);
API const Oid *CryptFindOIDInfo(U, const void *, U);
API int CryptDecodeObject(U, const char *, const B *, U, U, void *, U *);
API int CryptDecodeObjectEx(U, const char *, const B *, U, U, const void *, void *, U *);
API const Context *CertGetIssuerCertificateFromStore(H, const Context *, const Context *, U *);
API void *LocalFree(void *);
API const Context *CertFindCertificateInStore(H, U, U, U, const void *, const Context *);
API int CertStrToNameA(U, const char *, U, void *, B *, U *, const char **);
API int CertStrToNameW(U, const W *, U, void *, B *, U *, const W **);
API int CryptFormatObject(U, U, U, void *, const char *, const B *, U, void *, U *);
API U CertNameToStrW(U, const Blob *, U, W *, U);
API const Extension *CertFindExtension(const char *, U, const Extension *);
API int CertGetEnhancedKeyUsage(const Context *, U, Usage *, U *);
API int CertGetIntendedKeyUsage(U, const void *, B *, U);
API int CertAddCertificateLinkToStore(H, const Context *, U, const Context **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static int same(const void *a, const void *b, U n) {
    const B *x = a, *y = b;
    while (n--) if (*x++ != *y++) return 0;
    return 1;
}
static U encode(const B *in, U n, B *out) {
    static const char set[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    U used = 0;
    for (const char *p = "-----BEGIN CERTIFICATE-----\r\n"; *p; ++p) out[used++] = *p;
    for (U i = 0; i < n; i += 3) {
        U v = in[i] << 16 | (i + 1 < n ? in[i + 1] << 8 : 0) | (i + 2 < n ? in[i + 2] : 0);
        out[used++] = set[v >> 18];
        out[used++] = set[v >> 12 & 63];
        out[used++] = i + 1 < n ? set[v >> 6 & 63] : '=';
        out[used++] = i + 2 < n ? set[v & 63] : '=';
        if (i % 48 == 45) out[used++] = '\r', out[used++] = '\n';
    }
    for (const char *p = "\r\n-----END CERTIFICATE-----\r\n"; *p; ++p) out[used++] = *p;
    return used;
}

// Made for this test, its key is gone: digital signature and certificate
// signing, extended to code signing and 1.3.6.1.4.1.311.84.4.1.
static B described[] = {
    48, 130, 1, 128, 48, 130, 1, 38, 160, 3, 2, 1, 2, 2, 20, 33, 199, 64, 155, 218, 116, 9, 109, 110, 144, 103, 160, 98,
    83, 17, 217, 249, 189, 94, 252, 48, 10, 6, 8, 42, 134, 72, 206, 61, 4, 3, 2, 48, 21, 49, 19, 48, 17, 6, 3, 85,
    4, 3, 12, 10, 97, 110, 121, 79, 83, 32, 116, 101, 115, 116, 48, 32, 23, 13, 50, 54, 49, 50, 50, 54, 48, 51, 52, 55,
    51, 50, 90, 24, 15, 50, 48, 53, 49, 48, 56, 49, 55, 48, 51, 52, 55, 51, 50, 90, 48, 21, 49, 19, 48, 17, 6, 3,
    85, 4, 3, 12, 10, 97, 110, 121, 79, 83, 32, 116, 101, 115, 116, 48, 89, 48, 19, 6, 7, 42, 134, 72, 206, 61, 2, 1,
    6, 8, 42, 134, 72, 206, 61, 3, 1, 7, 3, 66, 0, 4, 215, 218, 145, 191, 239, 122, 234, 218, 159, 121, 2, 143, 214, 96,
    0, 142, 253, 213, 210, 134, 168, 127, 76, 189, 75, 163, 104, 252, 45, 77, 136, 182, 177, 66, 225, 45, 104, 227, 191, 252, 118, 82,
    70, 67, 240, 221, 235, 103, 224, 187, 135, 208, 34, 111, 242, 176, 87, 1, 229, 26, 141, 144, 134, 31, 163, 82, 48, 80, 48, 14,
    6, 3, 85, 29, 15, 1, 1, 255, 4, 4, 3, 2, 2, 132, 48, 31, 6, 3, 85, 29, 37, 4, 24, 48, 22, 6, 8, 43,
    6, 1, 5, 5, 7, 3, 3, 6, 10, 43, 6, 1, 4, 1, 130, 55, 84, 4, 1, 48, 29, 6, 3, 85, 29, 14, 4, 22,
    4, 20, 60, 238, 203, 87, 32, 131, 62, 192, 88, 143, 148, 105, 33, 253, 48, 210, 114, 10, 222, 53, 48, 10, 6, 8, 42, 134,
    72, 206, 61, 4, 3, 2, 3, 72, 0, 48, 69, 2, 32, 61, 197, 149, 109, 209, 110, 254, 140, 123, 67, 190, 9, 229, 80, 195,
    55, 231, 172, 75, 0, 55, 153, 130, 81, 197, 184, 173, 140, 110, 90, 106, 209, 2, 33, 0, 212, 43, 29, 96, 12, 128, 159, 132,
    182, 3, 164, 139, 97, 88, 122, 145, 149, 160, 60, 198, 70, 39, 14, 44, 237, 239, 203, 129, 196, 89, 135, 117,
};
static void usages(const Context *plain) {
    static union { Usage list; B bytes[512]; } out;
    static const char wanted[] = "1.3.6.1.4.1.311.84.4.1";
    const Context *c = NULL;
    Blob blob = {sizeof described, described};
    CHECK(CryptQueryObject(2, &blob, 2, 2, 0, NULL, NULL, NULL, NULL, NULL, (const void **)&c));
    U n = 0, full;
    CHECK(CertGetEnhancedKeyUsage(c, 0, NULL, &n) && n > sizeof(Usage) && n < sizeof out);
    full = n--;
    CHECK(!CertGetEnhancedKeyUsage(c, 0, &out.list, &n) && GetLastError() == 234 && n == full);
    for (U flags = 0; flags <= 2; flags += 2) {
        CHECK(CertGetEnhancedKeyUsage(c, flags, &out.list, &n) && !GetLastError() && out.list.n == 2);
        CHECK(same(out.list.ids[0], "1.3.6.1.5.5.7.3.3", 18) && same(out.list.ids[1], wanted, sizeof wanted));
    }
    n = sizeof out;
    CHECK(CertGetEnhancedKeyUsage(c, 4, &out.list, &n) && !out.list.n && GetLastError() == 0x80092004);
    CHECK(!CertGetEnhancedKeyUsage(c, 0, &out.list, NULL) && GetLastError() == 0x80070057);
    // Where CERT_INFO keeps its extensions.
    const B *info = c->info;
    U at = sizeof(void *) == 4 ? 104 : 192;
    const Extension *list = *(const Extension *const *)(info + at + sizeof(void *)), *found;
    CHECK((found = CertFindExtension("2.5.29.15", *(const U *)(info + at), list)) && found->critical);
    CHECK(!CertFindExtension("2.5.29.1", *(const U *)(info + at), list));
    B bits[4] = {9, 9, 9, 9};
    CHECK(CertGetIntendedKeyUsage(1, info, bits, 3) && bits[0] == 0x84 && !bits[1] && !bits[2] && bits[3] == 9);
    CHECK(CertFreeCertificateContext(c));
    // A root names no such use: good for all of them.
    n = sizeof out;
    if (!CertFindExtension("2.5.29.37", *(const U *)((const B *)plain->info + at),
                           *(const Extension *const *)((const B *)plain->info + at + sizeof(void *))))
        CHECK(CertGetEnhancedKeyUsage(plain, 0, &out.list, &n) && !out.list.n && GetLastError() == 0x80092004);
}

void mainCRTStartup(void) {
    static B pem[16384], buffer[4096];
    static W text[256];
    H root = CertOpenStore(10, 0, 0, 0x10000, L"ROOT"), store = 1, message = 1;
    const Context *first = CertEnumCertificatesInStore(root, NULL), *copy = NULL, *member;
    CHECK(first && first->size < 8192);
    usages(first);
    // Microsoft Root Certificate Authority 2011 by its SHA-1, exactly once
    static B microsoft[] = {0x8f, 0x43, 0x28, 0x8a, 0xd2, 0x72, 0xf3, 0x10, 0x3b, 0x6f,
                            0xb1, 0x42, 0x84, 0x85, 0xea, 0x30, 0x14, 0xc0, 0xbc, 0xfe};
    const Blob sha1 = {sizeof microsoft, microsoft};
    member = CertFindCertificateInStore(root, 1, 0, 0x10000, &sha1, NULL);
    CHECK(member && member->size == 1521 && !CertFindCertificateInStore(root, 1, 0, 0x10000, &sha1, member));
    // Binary, PEM, the wrong kind and damaged data.
    Blob blob = {first->size, first->data};
    U encoding = 0, content = 0, format = 0, n;
    CHECK(CryptQueryObject(2, &blob, 0x3ffe, 0xe, 0, &encoding, &content, &format, &store, &message, (const void **)&copy));
    CHECK(encoding == 1 && content == 1 && format == 1 && store && !message && copy);
    CHECK(copy->size == first->size && same(copy->data, first->data, copy->size));
    member = CertEnumCertificatesInStore(store, NULL);
    CHECK(member && member->size == first->size && !CertEnumCertificatesInStore(store, member));
    CHECK(CertCloseStore(store, 0) && CertFreeCertificateContext(copy));
    Blob armored = {encode(first->data, first->size, pem), pem};
    CHECK(CryptQueryObject(2, &armored, 2, 4, 0, NULL, &content, &format, NULL, NULL, (const void **)&copy));
    CHECK(content == 1 && format == 2 && copy->size == first->size && same(copy->data, first->data, copy->size));
    CHECK(!CryptQueryObject(2, &armored, 2, 2, 0, NULL, NULL, NULL, NULL, NULL, NULL) && GetLastError() == 0x80092009);
    CHECK(!CryptQueryObject(2, &blob, 1 << 8, 2, 0, NULL, NULL, NULL, NULL, NULL, NULL) && GetLastError() == 0x80092009);
    --blob.n;
    CHECK(!CryptQueryObject(2, &blob, 2, 2, 0, NULL, NULL, NULL, NULL, NULL, NULL) && GetLastError() == 0x80092009);
    // Properties.
    n = 0;
    CHECK(CertGetCertificateContextProperty(copy, 3, NULL, &n) && n == 20);
    n = 19;
    CHECK(!CertGetCertificateContextProperty(copy, 3, buffer, &n) && GetLastError() == 234 && n == 20);
    CHECK(CertGetCertificateContextProperty(copy, 3, buffer, &n) && n == 20);
    CHECK(CertGetCertificateContextProperty(first, 3, buffer + 20, &n) && same(buffer, buffer + 20, 20));
    n = 64;
    CHECK(CertGetCertificateContextProperty(copy, 107, buffer, &n) && n == 32);
    n = 64;
    CHECK(CertGetCertificateContextProperty(copy, 20, buffer, &n) && n);
    CHECK(!CertGetCertificateContextProperty(copy, 2, NULL, &n) && GetLastError() == 0x80092004);
    CHECK(!CertVerifyTimeValidity(NULL, copy->info));
    U early[2] = {0, 0}, late[2] = {0xffffffff, 0x7fffffff};
    CHECK(CertVerifyTimeValidity(early, copy->info) == -1 && CertVerifyTimeValidity(late, copy->info) == 1);
    // Names. A root is its own issuer.
    n = CertGetNameStringW(copy, 4, 0, NULL, NULL, 0);
    CHECK(n > 1 && n < 200 && CertGetNameStringW(copy, 4, 0, NULL, text, 256) == n && !text[n - 1] && text[n - 2]);
    CHECK(CertGetNameStringW(copy, 4, 1, NULL, text + 128, 128) == n && same(text, text + 128, n * 2));
    CHECK(CertGetNameStringW(copy, 4, 0, NULL, text, 4) == 4 && !text[3]);
    CHECK(CertGetNameStringW(copy, 3, 0, "2.5.4.99", text, 256) == 1 && !text[0]);
    char ansi[256];
    U wide = CertGetNameStringW(copy, 4, 0, NULL, text, 256);
    n = CertGetNameStringA(copy, 4, 0, NULL, NULL, 0);
    CHECK(n >= wide && n < 256 && CertGetNameStringA(copy, 4, 0, NULL, ansi, 256) == n && !ansi[n - 1] && (W)ansi[0] == text[0]);
    CHECK(CertGetNameStringA(copy, 4, 0, NULL, ansi, 4) == 4 && !ansi[3] && ansi[2]);
    CHECK(CertGetNameStringA(copy, 3, 0, "2.5.4.99", ansi, 256) == 1 && !ansi[0]);
    // Identifiers.
    const Oid *o = CryptFindOIDInfo(1, "1.3.14.3.2.26", 0);
    CHECK(o && o->size == sizeof *o && o->value == 0x8004 && o->group == 1 && o->name[0] == 's');
    CHECK(CryptFindOIDInfo(2, L"SHA1", 1) == o);
    U sha256 = 0x800c, pair[2] = {0x800c, 0x2400};
    CHECK((o = CryptFindOIDInfo(3, &sha256, 1)) && o->hash[3] == '2');
    CHECK((o = CryptFindOIDInfo(4, pair, 0)) && o->group == 4 && o->id[19] == '1' && o->id[20] == '1');
    CHECK(!CryptFindOIDInfo(1, "1.3.14.3.2.26", 4) && !CryptFindOIDInfo(1, "1.2.3", 0));
    // Decoders by number and by identifier.
    static const B ca[] = {0x30, 6, 1, 1, 0xff, 2, 1, 3}, leaf[] = {0x30, 0}, usage[] = {3, 2, 1, 6};
    static const B eku[] = {0x30, 10, 6, 8, 43, 6, 1, 5, 5, 7, 3, 3}, id[] = {4, 2, 0xab, 0xcd};
    static const B rsa[] = {0x30, 10, 2, 3, 0, 0x81, 0x02, 2, 3, 1, 0, 1};
    U *v = (U *)buffer;
    n = sizeof buffer;
    CHECK(CryptDecodeObject(0x10001, (const char *)15, ca, sizeof ca, 0, buffer, &n) && n == 12 && v[0] == 1 && v[1] == 1 && v[2] == 3);
    n = sizeof buffer;
    CHECK(CryptDecodeObject(1, "2.5.29.19", leaf, sizeof leaf, 0, buffer, &n) && !v[0] && !v[1]);
    struct { Blob bits; U unused; } *bits = (void *)buffer;
    n = sizeof buffer;
    CHECK(CryptDecodeObject(1, "2.5.29.15", usage, sizeof usage, 0, buffer, &n) && bits->bits.n == 1 && bits->bits.p[0] == 6 && bits->unused == 1);
    struct { U n; char **list; } *list = (void *)buffer;
    n = 4;
    CHECK(!CryptDecodeObject(1, (const char *)36, eku, sizeof eku, 0, buffer, &n) && GetLastError() == 234);
    CHECK(CryptDecodeObject(1, (const char *)36, eku, sizeof eku, 0, buffer, &n) && list->n == 1 && same(list->list[0], "1.3.6.1.5.5.7.3.3", 18));
    n = sizeof buffer;
    CHECK(CryptDecodeObject(1, "2.5.29.14", id, sizeof id, 0, buffer, &n) && ((Blob *)buffer)->n == 2 && ((Blob *)buffer)->p[1] == 0xcd);
    n = sizeof buffer;
    CHECK(CryptDecodeObject(1, (const char *)19, rsa, sizeof rsa, 0, buffer, &n) && n == 22 && v[2] == 0x31415352 && v[3] == 16 &&
          v[4] == 0x10001 && buffer[20] == 2 && buffer[21] == 0x81);
    CHECK(!CryptDecodeObject(1, (const char *)15, usage, sizeof usage, 0, NULL, &n) && GetLastError() == 0x80093103);
    // The same into memory that the call allocates.
    U *made = NULL;
    CHECK(CryptDecodeObjectEx(0x10001, (const char *)15, ca, sizeof ca, 0x8000, NULL, &made, &n) && made && n == 12 && made[0] == 1 && made[2] == 3);
    CHECK(!LocalFree(made));
    CHECK(!CryptDecodeObjectEx(1, (const char *)15, usage, sizeof usage, 0x8000, NULL, &made, &n) && !made && GetLastError() == 0x80093103);
    n = sizeof buffer;
    CHECK(CryptDecodeObjectEx(1, "2.5.29.19", leaf, sizeof leaf, 0, NULL, buffer, &n) && !v[0] && !v[1]);
    // A root has no issuer but itself. Without a revocation list that check stays open.
    U wanted = 2;
    CHECK(!CertGetIssuerCertificateFromStore(root, copy, NULL, &wanted) && GetLastError() == 0x80092007 && !wanted);
    wanted = 4;
    CHECK(!CertGetIssuerCertificateFromStore(root, copy, NULL, &wanted) && wanted == 0x10004);
    wanted = 8;
    CHECK(!CertGetIssuerCertificateFromStore(root, copy, NULL, &wanted) && GetLastError() == 87 && wanted == 8);
    // Stores that exist but are empty, and unknown ones.
    H my = CertOpenStore(10, 0x10001, 0, 0x1c204, L"My");
    CHECK(my && !CertEnumCertificatesInStore(my, NULL) && GetLastError() == 0x80092004 && CertCloseStore(my, 0));
    CHECK(!CertOpenStore(10, 0, 0, 0x14000, L"Mya") && GetLastError() == 2 && !CertOpenStore(10, 0, 0, 0x14000, L"M"));
    // A store with a name of its own is created, kept and written through.
    static const W own[] = L"WxeCertificateTest";
    my = CertOpenStore(10, 0, 0, 0x10000, own); // may be left over
    CHECK(my);
    while ((member = CertEnumCertificatesInStore(my, NULL))) CHECK(CertDeleteCertificateFromStore(member));
    CHECK(CertAddCertificateLinkToStore(my, copy, 1, NULL));
    CHECK(!CertAddCertificateLinkToStore(my, copy, 1, NULL) && GetLastError() == 0x80092005 && CertCloseStore(my, 0));
    CHECK(!CertOpenStore(10, 0, 0, 0x12000, own) && GetLastError() == 80);
    my = CertOpenStore(10, 0, 0, 0x1c000, own); // read only
    CHECK(my && (member = CertEnumCertificatesInStore(my, NULL)) && member->size == copy->size && same(member->data, copy->data, copy->size));
    CHECK(!CertDeleteCertificateFromStore(member) && GetLastError() == 5);
    CHECK(!CertAddCertificateLinkToStore(my, copy, 4, NULL) && GetLastError() == 5 && CertCloseStore(my, 0));
    my = CertOpenStore(9, 0, 0, 0x14000, "wxecertificatetest");
    CHECK(my && (member = CertEnumCertificatesInStore(my, NULL)) && CertDeleteCertificateFromStore(member));
    CHECK(!CertEnumCertificatesInStore(my, NULL) && CertCloseStore(my, 0));
    my = CertOpenStore(10, 0, 0, 0x14000, own);
    CHECK(my && !CertEnumCertificatesInStore(my, NULL) && CertCloseStore(my, 0));
    // Search by hash, by a part of the name in any case and by anything.
    my = CertOpenStore(2, 0, 0, 0x2204, NULL);
    CHECK(my && CertAddCertificateLinkToStore(my, copy, 4, NULL));
    n = 20;
    CHECK(CertGetCertificateContextProperty(copy, 3, buffer, &n));
    Blob hash = {20, buffer};
    CHECK((member = CertFindCertificateInStore(my, 1, 0, 0x10000, &hash, NULL)) && member->size == copy->size);
    CHECK(!CertFindCertificateInStore(my, 1, 0, 0x10000, &hash, member) && GetLastError() == 0x80092004);
    n = CertGetNameStringW(copy, 4, 0, NULL, text, 256);
    for (U i = 0; i < n; ++i) if (text[i] >= 'a' && text[i] <= 'z') text[i] -= 32;
    CHECK((member = CertFindCertificateInStore(my, 1, 0, 0x80007, text + 1, NULL)) && CertFreeCertificateContext(member));
    CHECK((member = CertFindCertificateInStore(my, 1, 0, 0xb0000, copy->info, NULL)) && CertFreeCertificateContext(member));
    ++buffer[0];
    CHECK(!CertFindCertificateInStore(my, 1, 0, 0x10000, &hash, NULL));
    CHECK((member = CertFindCertificateInStore(my, 1, 0, 0, NULL, NULL)) && CertFreeCertificateContext(member) && CertCloseStore(my, 0));
    // Names from text: quotes, joined parts in DER order, encodings, errors.
    static const B name[] = {0x30, 28, 0x31, 11, 0x30, 9, 6, 3, 85, 4, 6, 0x13, 2, 'U', 'S',
                             0x31, 13, 0x30, 11, 6, 3, 85, 4, 3, 0x1e, 4, 0, 0xe4, 0, 'b'};
    const W *where;
    n = sizeof buffer;
    CHECK(CertStrToNameW(1, L"C=US, cn = \x00e4" L"b ", 3, NULL, buffer, &n, &where) && !where && n == 30);
    CHECK(same(buffer, name, sizeof name));
    n = 5;
    CHECK(!CertStrToNameW(1, L"C=US", 3, NULL, buffer, &n, NULL) && GetLastError() == 234 && n == 15);
    n = sizeof buffer;
    CHECK(CertStrToNameW(1, L"O=\"A, \"\"B\"\"\"; OID.2.5.4.11=x+CN=yy", 3, NULL, buffer, &n, NULL));
    Blob dn = {n, buffer};
    CHECK(CertNameToStrW(1, &dn, 3, text, 256) == 27 && same(text, L"O=\"A, \"\"B\"\"\", OU=x + CN=yy", 54));
    U bytes = sizeof text;
    CHECK(CryptFormatObject(1, 0, 0, NULL, (const char *)7, name, sizeof name, text, &bytes) && bytes == 24 && same(text, L"C=US, CN=\x00e4" L"b", 24));
    bytes = sizeof text;
    CHECK(CryptFormatObject(1, 0, 1, NULL, (const char *)7, name, sizeof name, text, &bytes) && bytes == 28 && same(text, L"C=US\r\nCN=\x00e4" L"b\r\n", 28));
    CHECK(!CryptFormatObject(1, 0, 0, NULL, (const char *)7, name, sizeof name, text, (bytes = 4, &bytes)) && GetLastError() == 234 && bytes == 24);
    bytes = sizeof text;
    CHECK(CryptFormatObject(1, 0, 0, NULL, "1.2.3", id, sizeof id, text, &bytes) && bytes == 24 && same(text, L"04 02 ab cd", 24));
    n = sizeof buffer;
    CHECK(CertStrToNameW(1, L"O=a, C=US", 0x2000003, NULL, buffer, &n, NULL) && buffer[10] == 6);
    n = sizeof buffer;
    CHECK(CertStrToNameW(1, L"", 3, NULL, buffer, &n, NULL) && n == 2 && buffer[0] == 0x30 && !buffer[1]);
    static const W bad[] = L"CN=a, bad";
    CHECK(!CertStrToNameW(1, bad, 3, NULL, NULL, &n, &where) && GetLastError() == 0x80092023 && where == bad + 6);
    static const char narrow[] = "CN=a, bad", *spot;
    CHECK(!CertStrToNameA(1, narrow, 3, NULL, NULL, &n, &spot) && GetLastError() == 0x80092023 && spot == narrow + 6);
    n = sizeof buffer;
    CHECK(CertStrToNameA(1, "C=US", 3, NULL, buffer, &n, &spot) && !spot && n == 15 && buffer[13] == 'U');
    CHECK(!CertStrToNameW(1, L"CN=\"a", 3, NULL, NULL, &n, NULL) && GetLastError() == 0x80092023);
    CHECK(!CertStrToNameW(1, L"C=Germany", 3, NULL, NULL, &n, NULL) && GetLastError() == 0x80092022);
    CHECK((member = CertFindCertificateInStore(root, 1, 0, 0, NULL, NULL)) && CertFreeCertificateContext(member));
    CHECK(CertFreeCertificateContext(copy) && CertFreeCertificateContext(first) && CertCloseStore(root, 0));
    ExitProcess(0);
}
