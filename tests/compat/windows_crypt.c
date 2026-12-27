// Freestanding PE32 and PE32+ signature and trust checks for authorized offline media.
#include <stdint.h>
#include <stddef.h>
#ifdef _M_IX86
#include "windows_com.h"
#include "windows_registry.h"
#endif
typedef uintptr_t Handle;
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
API void ExitProcess(U);
API U GetLastError(void);
API U GetFileAttributesW(const W *);
API Handle GetProcessHeap(void);
API void *HeapAlloc(Handle, U, size_t);
API int HeapFree(Handle, U, void *);
API int CryptQueryObject(U, const void *, U, U, U, U *, U *, U *, Handle *, Handle *, const void **);
API int CertCloseStore(Handle, U);
API int CryptMsgClose(Handle);
API int CryptMsgGetParam(Handle, U, U, void *, U *);
API Handle CryptMsgOpenToDecode(U, U, U, Handle, void *, void *);
API int CryptMsgUpdate(Handle, const Byte *, U, int);
API int CryptDecodeObject(U, const char *, const Byte *, U, U, void *, U *);
API U WinVerifyTrust(Handle, const void *, void *);
API U WinVerifyTrustEx(Handle, const void *, void *);
API U *WTHelperProvDataFromStateData(Handle);
API U *WTHelperGetProvSignerFromChain(const U *, U, int, U);
API int CertVerifyCertificateChainPolicy(uintptr_t, const U *, const U *, U *);
API U CertNameToStrW(U, const Blob *, U, W *, U);
API U CoInitializeEx(void *, U);
API U CoGetApartmentType(int *, int *);
API void CoUninitialize(void);

typedef struct {
    U kind;
    union {
        W *text;
        struct {
            Byte id[16];
            Blob data;
        } moniker;
    };
} Link;
typedef struct {
    W *program;
    Link *more, *publisher;
} Opus;
static const char opus_id[] = "1.3.6.1.4.1.311.2.1.12";
static int test_opus(void) {
    const Byte value[] = {0x30, 22, 0xa0, 6, 0x80, 4, 0, 'W', 0x03, 0xa9,
                          0xa1, 4, 0x80, 2, 'x', ':', 0xa2, 6, 0xa2, 4, 0x81, 2, 'a', 'b'};
    uintptr_t storage[40] = {77};
    U n;
    Opus *out = (Opus *)storage;
    if (!CryptDecodeObject(1, opus_id, value, sizeof value, 0, NULL, &n) ||
        n < sizeof(Opus) + 2 * sizeof(Link) || n > sizeof storage)
        return 140;
    U short_size = n - 1;
    if (CryptDecodeObject(1, opus_id, value, sizeof value, 0, out, &short_size) ||
        GetLastError() != 234 || short_size != n || storage[0] != 77)
        return 141;
    if (!CryptDecodeObject(0x10001, (const char *)2007, value, sizeof value, 0, out, &n) ||
        !out->program || out->program[0] != 'W' || out->program[1] != 0x3a9 || out->program[2] ||
        !out->more || out->more->kind != 1 || out->more->text[1] != ':' || out->more->text[2] ||
        !out->publisher || out->publisher->kind != 3 || out->publisher->text[0] != 'a' ||
        out->publisher->text[2])
        return 142;
    const Byte odd[] = {0x30, 5, 0xa0, 3, 0x80, 1, 1};
    const Byte dup[] = {0x30, 8, 0xa0, 2, 0x80, 0, 0xa0, 2, 0x80, 0};
    if (CryptDecodeObject(1, opus_id, value, sizeof value - 1, 0, NULL, &n) ||
        CryptDecodeObject(1, opus_id, odd, sizeof odd, 0, NULL, &n) ||
        CryptDecodeObject(1, opus_id, dup, sizeof dup, 0, NULL, &n) ||
        CryptDecodeObject(1, "1.2.3", value, sizeof value, 0, NULL, &n) || GetLastError() != 2 ||
        CryptMsgOpenToDecode(0x10001, 1, 0, 0, NULL, NULL))
        return 143;
    return 0;
}

static Attribute *find_attribute(Attributes a, const char *id) {
    for (U i = 0; i < a.count; i++) {
        const char *p = a.list[i].id;
        U j = 0;
        while (id[j] && id[j] == p[j])
            j++;
        if (!id[j] && !p[j] && a.list[i].count)
            return a.list + i;
    }
    return NULL;
}

// Pinned retail media have a nested signer with a signed serial number.
// Read the actual product metadata, without invoking the installer.
static int check_nested(Attributes attrs, const W *expected) {
    Handle heap = GetProcessHeap();
    U size;
    Attribute *a = find_attribute(attrs, "1.3.6.1.4.1.311.2.4.1");
    Handle h = CryptMsgOpenToDecode(0x10001, 4, 0, 0, NULL, NULL);
    if (!a || !h || !CryptMsgUpdate(h, a->values->data, a->values->bytes, 1) ||
        !CryptMsgGetParam(h, 6, 0, NULL, &size))
        return 144;
    Signer *s = HeapAlloc(heap, 0, size);
    if (!s || !CryptMsgGetParam(h, 6, 0, s, &size) || !CryptMsgClose(h) ||
        !s->serial.bytes || !(s->serial.data[s->serial.bytes - 1] & 128))
        return 145;
    a = find_attribute(s->authenticated, opus_id);
    if (!a || !CryptDecodeObject(0x10001, a->id, a->values->data, a->values->bytes, 0, NULL, &size))
        return 146;
    Opus *out = HeapAlloc(heap, 0, size);
    if (!out || !CryptDecodeObject(0x10001, a->id, a->values->data, a->values->bytes, 0, out, &size) ||
        !HeapFree(heap, 0, s) || !out->program || out->more || out->publisher)
        return 147;
    for (U i = 0; ; i++) {
        if (out->program[i] != expected[i])
            return 148;
        if (!expected[i])
            break;
    }
    return HeapFree(heap, 0, out) ? 0 : 149;
}

#ifdef _M_IX86
static int verified_provider(U *provider, U *data, U *params, U *result) {
    if (!provider || provider[0] != 136 || provider[1] != (U)data || provider[16] != 1 ||
        WTHelperGetProvSignerFromChain(provider, 1, 0, 0) ||
        WTHelperGetProvSignerFromChain(provider, 0, 1, 0))
        return 0;
    U *signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if (!signer || (U)signer != provider[17] || signer[0] != 44 || signer[3] != 3 ||
        !signer[4] || !signer[6] || signer[7] || !signer[10])
        return 0;
    U *chain = (U *)signer[10];
    if (chain[0] != 56 || chain[1] || chain[3] != 1 || !chain[4])
        return 0;
    U *simple = *(U **)chain[4];
    if (!simple || simple[3] != 3 || !simple[4])
        return 0;
    for (U i = 0; i < 3; i++) {
        U *cert = (U *)signer[4] + i * 15;
        U *element = ((U **)simple[4])[i];
        if (cert[0] != 60 || !cert[1] || cert[3] != (i == 2) ||
            !element || (U)element != cert[14] || element[1] != cert[1])
            return 0;
        U *context = (U *)cert[1];
        U *info = (U *)context[3];
        if (!context[1] || *(Byte *)context[1] != 0x30 || !context[2] ||
            !info || info[0] != 2 || !info[1] || !info[6] || !info[12] || !info[26])
            return 0;
    }
    if (!CertVerifyCertificateChainPolicy(7, chain, params, result) ||
        result[1] || result[2] != UINT32_MAX || result[3] != UINT32_MAX)
        return 0;
    // The application root policy requires a different Microsoft root.
    params[1] = 0x20000;
    if (!CertVerifyCertificateChainPolicy(7, chain, params, result) ||
        result[1] != 0x800b0109 || result[2] || result[3] != 2)
        return 0;
    params[1] = 0;
    if (!CertVerifyCertificateChainPolicy(1, chain, params, result) || result[1] ||
        !CertVerifyCertificateChainPolicy(2, chain, params, result) || result[1] ||
        CertVerifyCertificateChainPolicy(3, chain, params, result))
        return 0;
    chain[1] = 1;
    if (CertVerifyCertificateChainPolicy(7, chain, params, result))
        return 0;
    chain[1] = 0;
    return !CertVerifyCertificateChainPolicy(7, simple, params, result) &&
           CertVerifyCertificateChainPolicy(7, chain, params, result) && !result[1];
}

static int trust_status(const W *path, U expected) {
    const U policy[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    U file[4] = {16, (U)path, 0, 0};
    U data[13] = {52, 0, 0, 2, 0, 1, (U)file, 1, 0, 0, 0x40, 0, 0};
    if (WinVerifyTrustEx(0, NULL, data) != 0x800b0002 || WinVerifyTrust(0, policy, data) != expected)
        return 0;
    U handle = data[8];
    U *provider = WTHelperProvDataFromStateData(handle);
    U params[3] = {12, 0, 0}, result[5] = {20, 1, 0, 0, 0};
    if (expected ? (handle || provider) : !verified_provider(provider, data, params, result))
        return 0;
    U *chain = provider ? (U *)((U *)provider[17])[10] : NULL;
    data[7] = 2;
    if (WinVerifyTrust(UINT32_MAX, policy, data) || data[8] || WTHelperProvDataFromStateData(handle) ||
        WTHelperGetProvSignerFromChain(provider, 0, 0, 0) ||
        CertVerifyCertificateChainPolicy(7, chain, params, result))
        return 0;
    data[8] = handle;
    return !handle || WinVerifyTrustEx(0, policy, data) == 0x80070006;
}

#else
#include "windows_trust64.h"
#endif

static int check_signed(const W *path, const W *expected) {
    Handle store = 0, msg = 0;
    U content = 0, format = 0, encoding = 0;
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
    Handle heap = GetProcessHeap();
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
    if (expected) {
        int nested = check_nested(info->unauthenticated, expected);
        if (nested)
            return nested;
    }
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
    Handle clone = CryptMsgOpenToDecode(encoding, 0, 2, 0, NULL, NULL);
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

#ifdef _M_IX86
API U GetFileVersionInfoSizeW(const W *, U *);
API U GetFileVersionInfoSizeA(const char *, U *);
API U GetFileVersionInfoSizeExW(U, const W *, U *);
API U GetFileVersionInfoSizeExA(U, const char *, U *);
API int GetFileVersionInfoExW(U, const W *, U, U, void *);
API int GetFileVersionInfoExA(U, const char *, U, U, void *);
API int GetFileVersionInfoW(const W *, U, U, void *);
API int GetFileVersionInfoA(const char *, U, U, void *);
API int VerQueryValueW(const void *, const W *, void **, U *);
API int VerQueryValueA(const void *, const char *, void **, U *);

static int check_version(const W *path, const char *ansi, unsigned build, unsigned revision,
                         const char *expected) {
    U handle = 123, size = GetFileVersionInfoSizeA(ansi, &handle);
    if (!size || handle || size != GetFileVersionInfoSizeW(path, NULL) ||
        size != GetFileVersionInfoSizeExW(2, path, NULL) || size != GetFileVersionInfoSizeExA(1, ansi, NULL) ||
        GetFileVersionInfoSizeExA(8, ansi, NULL) || GetLastError() != 87)
        return 151;
    Handle heap = GetProcessHeap();
    Byte *data = HeapAlloc(heap, 0, size + 1);
    if (!data)
        return 152;
    data[size] = 77;
    data[size - 1] = 99;
    if (GetFileVersionInfoA(ansi, 0, size - 1, data) || GetLastError() != 122 ||
        data[size - 1] != 99 || !GetFileVersionInfoW(path, 0, size, data) ||
        !GetFileVersionInfoExA(1, ansi, 0, size, data) || !GetFileVersionInfoExW(2, path, 0, size, data))
        return 153;
    U n = 0;
    void *out = NULL;
    if (!VerQueryValueA(data, "\\", &out, &n) || n != 52)
        return 154;
    U *fixed = out;
    if (fixed[0] != 0xfeef04bd || fixed[2] != 0x00100000 || fixed[3] != ((build << 16) | revision))
        return 155;
    if (!VerQueryValueW(data, L"\\VarFileInfo\\Translation", &out, &n) || n != 4 ||
        *(U *)out != 0x04e40000 || !GetFileVersionInfoA(ansi, 0, size, data))
        return 156;
    if (!VerQueryValueA(data, "\\stringfileinfo\\000004e4\\fileversion", &out, &n) || n != 17)
        return 157;
    const char *text = out;
    if (!VerQueryValueW(data, L"\\StringFileInfo\\000004E4\\FileVersion", &out, &n) || n != 17)
        return 158;
    for (U i = 0; i < n; ++i)
        if (text[i] != expected[i] || ((W *)out)[i] != (W)expected[i])
            return 159;
    if (VerQueryValueW(data, L"\\VarFileInfo\\Absent", &out, &n) || out || n)
        return 160;
    data[0] = 6;
    data[1] = 0;
    if (VerQueryValueA(data, "\\", &out, &n) || n || out || data[size] != 77)
        return 161;
    return HeapFree(heap, 0, data) ? 0 : 162;
}

static int check_versions(int odt, int retail) {
    if (GetFileVersionInfoSizeW(L"C:/Users/Default/odt/checkcrypt.exe", NULL))
        return 150;
    int err = 0;
    if (odt)
        err = check_version(L"C:/Users/Default/odt/odt.exe", "C:/Users/Default/odt/odt.exe",
                            20527, 20150, "16.0.20527.20150");
    if (!err && odt)
        err = check_version(L"C:/Users/Default/odt/setup.exe", "C:/Users/Default/odt/setup.exe",
                            20527, 20150, "16.0.20527.20150");
    if (!err && retail)
        err = check_version(L"C:/Users/Default/Office/Setup32.exe", "C:/Users/Default/Office/Setup32.exe",
                            17928, 20148, "16.0.17928.20148");
    if (!err && retail)
        err = check_version(L"C:/Users/Default/Office/Setup64.exe", "C:/Users/Default/Office/Setup64.exe",
                            17928, 20148, "16.0.17928.20148");
    if (!err && GetFileAttributesW(L"C:/Users/Default/odt/setup64.exe") != UINT32_MAX)
        err = check_version(L"C:/Users/Default/odt/setup64.exe", "C:/Users/Default/odt/setup64.exe",
                            17928, 20148, "16.0.17928.20148");
    if (!err && GetFileAttributesW(L"C:/Users/Default/odt/c2r/officeclicktorun.exe") != UINT32_MAX)
        err = check_version(L"C:/Users/Default/odt/c2r/officeclicktorun.exe",
                            "C:/Users/Default/odt/c2r/officeclicktorun.exe", 17928, 20148, "16.0.17928.20148");
    return err;
}

#endif

#include "windows_catalog_attrs.h"
#include "windows_catalog_admin.h"
#include "windows_bcrypt.h"
#include "windows_msdelta.h"
#include "windows_rstrtmgr.h"
#include "windows_thread_open.h"

static int run(void) {
    int retail = GetFileAttributesW(L"C:/Users/Default/Office/Setup32.exe") != UINT32_MAX;
    int odt = !retail || GetFileAttributesW(L"C:/Users/Default/odt/odt.exe") != UINT32_MAX;
#ifdef _M_IX86
    int version = check_versions(odt, retail);
    if (version)
        return version;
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
#endif
    Handle msg = 1;
    if (CryptQueryObject(1, L"C:/Users/Default/odt/checkcrypt.exe", 1 << 10, 2, 0, NULL, NULL, NULL, NULL, &msg,
                         NULL) ||
        msg || GetLastError() != 0x80092009)
        return 119;
    Byte indefinite[] = {0x30, 0x80, 0, 0};
    Blob malformed = {sizeof indefinite, indefinite};
    if (CryptQueryObject(2, &malformed, 1 << 8, 2, 0, NULL, NULL, NULL, NULL, &msg, NULL) || msg)
        return 120;
    int code = test_catalog_attrs();
    if (!code)
        code = test_catalog_admin();
    if (!code)
        code = test_bcrypt();
    if (!code)
        code = test_msdelta();
    if (!code)
        code = test_restart_manager();
    if (!code)
        code = test_thread_open();
    if (!code)
        code = test_short_paths();
    if (!code)
        code = test_opus();
    if (!code && odt)
        code = check_signed(L"C:/Users/Default/odt/odt.exe", NULL);
    if (!code && odt)
        code = check_signed(L"C:/Users/Default/odt/setup.exe", NULL);
    if (!code && retail)
        code = check_signed(L"C:/Users/Default/Office/Setup32.exe",
                            L"_culture_en-us_platform_x32_productreleaseid_O365ProPlusRetail");
    if (!code && retail)
        code = check_signed(L"C:/Users/Default/Office/Setup64.exe",
                            L"_culture_en-us_platform_x64_productreleaseid_O365ProPlusRetail");
    if (!code && retail) {
        // Verification must fail closed even when both signatures and
        // chains are valid but current revocation evidence is unavailable.
        U expected = GetFileAttributesW(L"C:/Windows/WXETrust/msroot2010.crt") == UINT32_MAX
                         ? 0x800b0109 : 0x80092013;
        if (GetFileAttributesW(L"C:/Windows/WXETrust/timestamp.crl") != UINT32_MAX)
            expected = 0;
        if (!trust_status(L"C:/Users/Default/odt/checkcrypt.exe", 0x800b0100))
            return 163;
        if (!trust_status(L"C:/Users/Default/Office/Setup32.exe", expected) ||
            !trust_status(L"C:/Users/Default/Office/Setup64.exe", expected))
            return 164;
        if (!trust_status(L"C:/Users/Default/Office/Data/v32.cab", expected) ||
            !trust_status(L"C:/Users/Default/Office/Data/v64.cab", expected))
            return 165;
    }
    if (!code && GetFileAttributesW(L"C:/Users/Default/odt/setup64.exe") != UINT32_MAX)
        code = check_signed(L"C:/Users/Default/odt/setup64.exe", NULL);
    return code;
}

void mainCRTStartup(void) { ExitProcess(run()); }
