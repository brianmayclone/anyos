// SPDX-License-Identifier: MIT
// Both ABIs. The full offline x64 media add a SHA-256-pinned catalog.
// Reading its metadata is independent of trust in its signature.
#pragma once
typedef struct {
    U size;
    W *tag;
    U flags, length;
    Byte *value;
    U reserved;
} TestCatAttr;
API Handle CryptCATOpen(const W *, U, Handle, U, U);
API int CryptCATClose(Handle);
API TestCatAttr *CryptCATEnumerateCatAttr(Handle, TestCatAttr *);

static int test_catalog_attrs(void) {
    const W *path = L"C:/Users/Default/odt/Office/Data/16.0.17928.20148/stream.x64.x-none.dat.cat";
    if (CryptCATClose(0) || GetLastError() != 87 ||
        CryptCATEnumerateCatAttr(UINTPTR_MAX, NULL) || GetLastError() != 87)
        return 181;
    if (CryptCATOpen(L"C:/Users/Default/odt/checkcrypt.exe", 4, 0, 0, 0) != UINTPTR_MAX ||
        GetLastError() != 0x8009200d ||
        CryptCATOpen(L"C:/Users/Default/odt/nocatalog.cat", 0, 0, 0, 0) != UINTPTR_MAX)
        return 182;
    if (GetFileAttributesW(path) == UINT32_MAX)
        return 0;
    if (CryptCATOpen(path, 0x10000000, 0, 0, 0) != UINTPTR_MAX || GetLastError() != 50 ||
        CryptCATOpen(path, 0, 0, 0, 42) != UINTPTR_MAX || GetLastError() != 87)
        return 183;
    Handle cat = CryptCATOpen(path, 4, 0, 0x200, 0x10001);
    Handle other = CryptCATOpen(path, 0, 0, 0, 0);
    if (!cat || cat == UINTPTR_MAX || !other || other == UINTPTR_MAX || cat == other)
        return 184;
    TestCatAttr *attr = CryptCATEnumerateCatAttr(cat, NULL);
    static const W key[] = L"OfficeVersion";
    static const W version[] = L"16.0.17928.20148";
    if (!attr || attr->size != sizeof(*attr) || attr->reserved || attr->flags != 0x10010001 ||
        attr->length != sizeof(version) || !attr->value || !attr->tag)
        return 185;
    for (U i = 0; i < sizeof(key) / sizeof(W); i++)
        if (attr->tag[i] != key[i])
            return 186;
    for (U i = 0; i < sizeof(version); i++)
        if (attr->value[i] != ((const Byte *)version)[i])
            return 187;
    if (CryptCATEnumerateCatAttr(cat, attr) || GetLastError() != 259 ||
        CryptCATEnumerateCatAttr(cat, NULL) != attr ||
        CryptCATEnumerateCatAttr(other, attr) || GetLastError() != 87)
        return 188;
    if (!CryptCATClose(cat) || CryptCATClose(cat) || GetLastError() != 87 ||
        CryptCATEnumerateCatAttr(cat, NULL) || GetLastError() != 87 ||
        !CryptCATEnumerateCatAttr(other, NULL) || !CryptCATClose(other))
        return 189;
    return 0;
}
