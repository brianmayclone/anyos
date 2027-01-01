// SPDX-License-Identifier: MIT
// Run as UID 1000. An installer requests inheritance on an already matching
// temporary file with eight zero bytes instead of an initialized ACL.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathW(U, W *);
API U GetCurrentProcessId(void);
API int CreateDirectoryW(const W *, const void *);
API int RemoveDirectoryW(const W *);
API void *CreateFileW(const W *, U, U, const void *, U, U, void *);
API int CloseHandle(void *);
API int DeleteFileW(const W *);
API void *LocalFree(void *);
API U GetNamedSecurityInfoW(const W *, U, U, void **, void **, void **, void **, void **);
API U SetNamedSecurityInfoW(const W *, U, U, const void *, const void *, const void *, const void *);
API U GetSecurityDescriptorLength(const void *);
API int IsValidAcl(const void *);

static W folder[320], file[340];
static U append(W *path, U at, const W *text) {
    while (*text) path[at++] = *text++;
    path[at] = 0;
    return at;
}

static int same(const void *a, const void *b, U size) {
    const uint8_t *x = a, *y = b;
    while (size--) if (*x++ != *y++) return 0;
    return 1;
}

// Mode 0xfff grants full access to the owner, root, group and everyone.
// The directory additionally has object and container inheritance flags.
static int full(const U *acl, U flags) {
    if (!acl || !IsValidAcl(acl) || acl[1] != 4) return 0;
    const U *ace = acl + 2;
    for (U i = 0; i < 4; ++i) {
        U size = i == 3 ? 20 : 24;
        if (ace[0] != ((size << 16) | flags) || ace[1] != 0x1f01ff) return 0;
        ace += size / 4;
    }
    return 1;
}

static int unchanged(const W *path, void *before) {
    void *after = 0;
    if (GetNamedSecurityInfoW(path, 1, 7, 0, 0, 0, 0, &after) || !after) return 0;
    U size = GetSecurityDescriptorLength(before);
    int ok = size && size == GetSecurityDescriptorLength(after) && same(before, after, size);
    LocalFree(after);
    return ok;
}

static U probe(void) {
    void *owner, *group, *acl, *before, *parent, *po, *pg, *pa;
    if (GetNamedSecurityInfoW(folder, 1, 7, &po, &pg, &pa, 0, &parent)) return 20;
    if (GetNamedSecurityInfoW(file, 1, 7, &owner, &group, &acl, 0, &before)) return 21;
    const U uid[] = {0x201, 22u << 24, 1, 1000};
    if (!owner || !po || !group || !pg || !same(owner, uid, sizeof uid) ||
        !same(po, owner, sizeof uid) || !same(pg, group, sizeof uid)) return 22;
    if (!full(pa, 0x300)) return 23;
    if (!full(acl, 0)) return 24;

    const U inherit = 0x20000004;
    U zero[2] = {0, 0}, bad[2] = {0, 1u << 24};
    if (IsValidAcl(zero) || IsValidAcl(bad)) return 25;
    U status = SetNamedSecurityInfoW(file, 1, inherit, 0, 0, zero, 0);
    // Preserve the primary result until all comparison cases have run.
    if (status && status != 1336) return status;
    if (!unchanged(file, before) || zero[0] || zero[1] || IsValidAcl(zero)) return 26;
    if (SetNamedSecurityInfoW(file, 1, 4, 0, 0, zero, 0) != 1336) return 30;
    if (SetNamedSecurityInfoW(file, 1, inherit, 0, 0, bad, 0) != 1336) return 31;
    if (SetNamedSecurityInfoW(folder, 1, inherit, 0, 0, zero, 0) != 1336) return 32;
    if (SetNamedSecurityInfoW(file, 1, inherit, 0, 0, 0, 0) != 50) return 33;
    if (SetNamedSecurityInfoW(file, 1, inherit | 8, 0, 0, zero, zero) != 50) return 34;
    if (SetNamedSecurityInfoW(file, 1, inherit, 0, 0, zero, zero) != 1336) return 35;
    if (SetNamedSecurityInfoW(file, 1, inherit, owner, 0, zero, 0) != 1336) return 38;
    if (SetNamedSecurityInfoW(file, 1, inherit, 0, group, zero, 0) != 1336) return 39;
    // An initialized, empty ACL takes the normal permission-change path.
    // The standard account cannot change permissions on an existing file.
    U empty[2] = {0x00080002, 0};
    if (!IsValidAcl(empty)) return 42;
    if (SetNamedSecurityInfoW(file, 1, inherit, 0, 0, empty, 0) != 5) return 43;
    if (!unchanged(file, before) || !unchanged(folder, parent)) return 36;
    LocalFree(before);
    LocalFree(parent);
    return status;
}

void mainCRTStartup(void) {
    U n = GetTempPathW(260, folder), id = GetCurrentProcessId();
    if (n <= 9 || n >= 260 || folder[n - 1] != '\\' ||
        !same(folder, L"C:\\Users\\", 9 * sizeof(W))) ExitProcess(10);
    n = append(folder, n, L"inherit3046-");
    for (int shift = 28; shift >= 0; shift -= 4) folder[n++] = 'A' + ((id >> shift) & 15);
    folder[n] = 0;
    if (!CreateDirectoryW(folder, 0)) ExitProcess(11);
    append(file, append(file, 0, folder), L"\\output.dll");
    void *handle = CreateFileW(file, 0x40000000, 0, 0, 1, 128, 0);
    if (handle == (void *)-1 || !CloseHandle(handle)) ExitProcess(12);
    U status = probe(), zero[2] = {0, 0};
    if (!DeleteFileW(file)) ExitProcess(40);
    if (SetNamedSecurityInfoW(file, 1, 0x20000004, 0, 0, zero, 0) != 2) status = 37;
    if (!RemoveDirectoryW(folder)) ExitProcess(41);
    ExitProcess(status);
}
