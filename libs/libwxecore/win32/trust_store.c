// SPDX-License-Identifier: MIT
#include "dispatcher.h"
#include "trust_store.h"
typedef uint8_t u8;
extern void *malloc(size_t);
extern void free(void *);
extern u32 __stdcall GetTickCount(void);
extern void __stdcall GetSystemTime(u16 *);
extern void __stdcall GetSystemTimeAsFileTime(int64_t *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall CreateDirectoryW(const u16 *, const void *);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT int __stdcall GetFileAttributesExW(const u16 *, u32, void *);
DISPATCH_IMPORT u32 __stdcall GetCurrentProcessId(void);
extern int wxe_code_root(Bytes, AuthCertificate *);
extern Bytes wxe_download(const char *url, u32 limit, u32 budget);

enum { FILES = 10, ROOTS = 2, LIST_LIMIT = 1 << 20, RETRY = 300000, BUDGET = 5000 };
#define FOLDER L"C:\\Windows\\WXETrust"
#define SITE "http://www.microsoft.com/pkiops/crl/"
#define PRODUCTS "http://crl.microsoft.com/pki/crl/products/"
static const struct {
    const u16 *path;
    const char *url;
} files[FILES] = {
    {FOLDER L"\\msroot2010.crt", "http://www.microsoft.com/pki/certs/MicRooCerAut_2010-06-23.crt"},
    {FOLDER L"\\msroot2011.crt", "http://www.microsoft.com/pki/certs/MicRooCerAut2011_2011_03_22.crt"},
    {FOLDER L"\\root.crl", PRODUCTS "MicRooCerAut_2010-06-23.crl"},
    {FOLDER L"\\root2011.crl", PRODUCTS "MicRooCerAut2011_2011_03_22.crl"},
    {FOLDER L"\\codesign.crl", PRODUCTS "MicCodSigPCA_2010-07-06.crl"},
    {FOLDER L"\\codesign2011.crl", SITE "MicCodSigPCA2011_2011-07-08.crl"},
    {FOLDER L"\\timestamp.crl", SITE "Microsoft%20Time-Stamp%20PCA%202010(1).crl"},
    {FOLDER L"\\codesign2024.crl", SITE "Microsoft%20Code%20Signing%20PCA%202024.crl"},
    {FOLDER L"\\wincodesign2024.crl", SITE "Microsoft%20Windows%20Code%20Signing%20PCA%202024.crl"},
    {FOLDER L"\\timestamp2010.crl", PRODUCTS "MicTimStaPCA_2010-07-01.crl"},
};

static Bytes load(u32 index) {
    Bytes result = {0};
    uintptr_t file = CreateFileW(files[index].path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return result;
    int64_t size;
    if (GetFileSizeEx(file, &size) && size > 0 && size <= (index < ROOTS ? 16384 : LIST_LIMIT)) {
        u8 *bytes = malloc((u32)size);
        u32 done = 0, got;
        while (bytes && done < (u32)size && ReadFile(file, bytes + done, (u32)size - done, &got, NULL) && got)
            done += got;
        if (bytes && done == (u32)size)
            result = (Bytes){bytes, done};
        else if (bytes)
            free(bytes);
    }
    CloseHandle(file);
    return result;
}

static int due(u32 index) {
    enum { DAYS = 3 };
    struct {
        u32 attributes, created[2], accessed[2], written[2], size[2];
    } info;
    if (!GetFileAttributesExW(files[index].path, 0, &info))
        return 1;
    if (index < ROOTS)
        return 0; // never changes
    int64_t now, age;
    GetSystemTimeAsFileTime(&now);
    age = now - (int64_t)((uint64_t)info.written[1] << 32 | info.written[0]);
    return age < 0 || age > DAYS * 864000000000ll;
}

static int store_file(u32 index, Bytes data) {
    // Other processes read these files at any time.
    u16 name[64];
    u32 n = 0, id = GetCurrentProcessId();
    for (const u16 *p = FOLDER L"\\"; *p; ++p) name[n++] = *p;
    for (u32 i = 0; i < 8; ++i, id >>= 4) name[n++] = "0123456789abcdef"[id & 15];
    name[n++] = '0' + index;
    name[n] = 0;
    uintptr_t file = CreateFileW(name, 0x40000000u, 0, NULL, 2, 0x80, 0);
    if (file == UINTPTR_MAX)
        return 0;
    u32 written;
    int ok = WriteFile(file, data.p, data.n, &written, NULL) && written == data.n;
    CloseHandle(file);
    ok = ok && MoveFileExW(name, files[index].path, 1);
    if (!ok)
        DeleteFileW(name);
    return ok;
}

void wxe_refresh_trust(void) {
    static u32 asked, last;
    u32 now = GetTickCount();
    if (__atomic_exchange_n(&asked, 1, __ATOMIC_ACQ_REL) && now - __atomic_load_n(&last, __ATOMIC_RELAXED) < RETRY)
        return;
    __atomic_store_n(&last, now, __ATOMIC_RELAXED);
    CreateDirectoryW(FOLDER, NULL);
    for (u32 i = 0; i < FILES; ++i) {
        if (!due(i))
            continue;
        Bytes data = wxe_download(files[i].url, i < ROOTS ? 16384 : LIST_LIMIT, BUDGET);
        if (!data.n)
            return; // no connection, the other addresses would not answer either
        // Only one complete DER object, not the page of a hotel network.
        Bytes rest = data;
        AuthCertificate cert;
        if (der(&rest, 0x30, NULL, NULL) && !rest.n && (i >= ROOTS || wxe_code_root(data, &cert)))
            store_file(i, data);
        free((void *)data.p);
    }
}

static Bytes *slot(AuthStore *store, u32 index) {
    Bytes *const slots[FILES] = {&store->root, &store->root2011, &store->root_crl, &store->root2011_crl,
                                 &store->signing_crl, &store->signing2011_crl, &store->timestamp_crl,
                                 &store->signing2024_crl[0], &store->signing2024_crl[1], &store->timestamp2010_crl};
    return slots[index];
}
void wxe_load_trust(AuthStore *store) {
    u16 t[8] = {0};
    GetSystemTime(t);
    store->now.date = t[0] * 10000u + t[1] * 100u + t[3];
    store->now.clock = t[4] * 10000u + t[5] * 100u + t[6];
    for (u32 i = 0; i < FILES; ++i)
        *slot(store, i) = load(i);
}
void wxe_free_trust(AuthStore *store) {
    for (u32 i = 0; i < FILES; ++i)
        if (slot(store, i)->p)
            free((void *)slot(store, i)->p);
}
