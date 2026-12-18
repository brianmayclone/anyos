// SPDX-License-Identifier: MIT
// Exercise the installed hash index independently of the source catalog.
#pragma once

typedef struct {
    U size;
    W path[260];
} TestCatalogInfo;
API int CryptCATAdminAcquireContext(Handle *, const Byte *, U);
API int CryptCATAdminReleaseContext(Handle, U);
API Handle CryptCATAdminAddCatalog(Handle, const W *, const W *, U);
API int CryptCATAdminRemoveCatalog(Handle, const W *, U);
API int CryptCATAdminReleaseCatalogContext(Handle, Handle, U);
API int CryptCATCatalogInfoFromContext(Handle, TestCatalogInfo *, U);
API Handle CryptCATAdminEnumCatalogFromHash(Handle, const Byte *, U, U, const Handle *);

static int test_catalog_admin(void) {
    static const W valid[] = L"C:/Users/Default/odt/Office/Data/16.0.17928.20148/i640.cab.cat";
    static const W bad_time[] = L"C:/Users/Default/odt/Office/Data/16.0.17928.20148/stream.x64.x-none.dat.cat";
    static const W name[] = L"wxe-test.cat";
    // First member key in the pinned i640.cab.cat CTL.
    static const Byte hash[] = {0, 0xf9, 0xa6, 0xcb, 0xd9, 0x1c, 0x17, 0xdd, 0xb9, 0x98,
                                0xbf, 0x12, 0x19, 0xf9, 0x0c, 0xdb, 0x35, 0xeb, 0xd6, 0xba};
    static const Byte subsystem[16] = {0x45, 0x83, 0x16, 0x31};
    Handle admin, other;
    if (CryptCATAdminAcquireContext(&admin, NULL, 1) || admin ||
        !CryptCATAdminAcquireContext(&admin, NULL, 0) || !admin ||
        !CryptCATAdminAcquireContext(&other, subsystem, 0) || !other || other == admin)
        return 190;
    if (CryptCATAdminAddCatalog(admin, valid, L"..\\invalid.cat", 0) || GetLastError() != 87 ||
        CryptCATAdminRemoveCatalog(admin, L"../invalid.cat", 0) || GetLastError() != 87 ||
        CryptCATAdminAddCatalog(admin, valid, name, 1) || GetLastError() != 50)
        return 191;
    if (GetFileAttributesW(bad_time) != UINT32_MAX &&
        (CryptCATAdminAddCatalog(admin, bad_time, name, 0) || GetLastError() != 0x80096005))
        return 192;
    if (GetFileAttributesW(valid) != UINT32_MAX) {
        Handle stored = CryptCATAdminAddCatalog(admin, valid, name, 0);
        if (GetFileAttributesW(L"C:/Windows/WXETrust/msroot2011.crt") == UINT32_MAX) {
            if (stored)
                return 193;
        } else {
            TestCatalogInfo info;
            info.size = 0;
            if (!stored || CryptCATCatalogInfoFromContext(stored, &info, 0) ||
                CryptCATAdminReleaseContext(admin, 0) || GetLastError() != 170 ||
                CryptCATAdminReleaseCatalogContext(other, stored, 0))
                return 194;
            info.size = sizeof(info);
            if (!CryptCATCatalogInfoFromContext(stored, &info, 0) ||
                GetFileAttributesW(info.path) == UINT32_MAX)
                return 195;
            Handle cat = CryptCATOpen(info.path, 4, 0, 0x200, 0);
            if (cat == UINTPTR_MAX || !CryptCATEnumerateCatAttr(cat, NULL) || !CryptCATClose(cat) ||
                !CryptCATAdminReleaseCatalogContext(admin, stored, 0) ||
                CryptCATAdminReleaseCatalogContext(admin, stored, 0) ||
                !CryptCATAdminReleaseContext(admin, 0) || !CryptCATAdminAcquireContext(&admin, NULL, 0))
                return 196;
            Handle found = CryptCATAdminEnumCatalogFromHash(admin, hash, sizeof hash, 0, NULL);
            if (!found || CryptCATAdminEnumCatalogFromHash(other, hash, sizeof hash, 0, NULL) ||
                CryptCATAdminEnumCatalogFromHash(admin, hash, sizeof hash, 0, &found) ||
                !CryptCATAdminReleaseCatalogContext(admin, found, 0))
                return 197;
            if (!CryptCATAdminRemoveCatalog(admin, name, 0) || GetFileAttributesW(info.path) != UINT32_MAX ||
                CryptCATAdminEnumCatalogFromHash(admin, hash, sizeof hash, 0, NULL) ||
                GetFileAttributesW(valid) == UINT32_MAX)
                return 198;
            Handle unique = CryptCATAdminAddCatalog(admin, valid, NULL, 0);
            if (!unique || !CryptCATCatalogInfoFromContext(unique, &info, 0))
                return 200;
            const W *leaf = info.path;
            for (const W *p = leaf; *p; p++)
                if (*p == '\\')
                    leaf = p + 1;
            Handle duplicate = CryptCATAdminAddCatalog(admin, valid, leaf, 0);
            if (leaf == info.path || !*leaf || !duplicate || duplicate == unique ||
                !CryptCATAdminReleaseCatalogContext(admin, duplicate, 0) ||
                !CryptCATAdminReleaseCatalogContext(admin, unique, 0) ||
                !CryptCATAdminRemoveCatalog(admin, leaf, 0) || GetFileAttributesW(info.path) != UINT32_MAX)
                return 201;
        }
    }
    if (!CryptCATAdminReleaseContext(admin, 0) || CryptCATAdminReleaseContext(admin, 0) ||
        !CryptCATAdminReleaseContext(other, 0))
        return 199;
    return 0;
}
