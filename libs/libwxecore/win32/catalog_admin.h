// SPDX-License-Identifier: MIT
// Persistent catalog database scoped to the current WXE drive and
// subsystem GUID. The signed CTLs are the on-disk hash indexes. There is
// no separate mutable membership list to get out of sync with a catalog.
#pragma once

DISPATCH_IMPORT u32 __stdcall CoCreateGuid(void *);
DISPATCH_IMPORT int __stdcall CreateDirectoryW(const u16 *, const u32 *);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall FindClose(uintptr_t);
extern int memcmp(const void *, const void *, size_t);
extern u16 wxe_uppercase(u16);

static const u16 cat_root[] = L"C:\\Windows\\System32\\CatRoot";
enum { CAT_DIR = sizeof cat_root / sizeof(u16) + 39, CAT_PATH = 260 };
typedef struct {
    uintptr_t id;
    u32 users;
    u16 dir[CAT_DIR];
} CatAdmin;
typedef struct {
    uintptr_t id;
    CatAdmin *owner;
    u16 path[CAT_PATH];
} CatInfo;
typedef struct {
    u32 size;
    u16 path[CAT_PATH];
} PublicCatInfo;
_Static_assert(sizeof(PublicCatInfo) == 524, "CATALOG_INFO");

static CatAdmin admins[32];
static CatInfo cat_infos[64];

static void cat_guid(u16 *out, const u8 *guid) {
    static const u8 order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    const char *hex = "0123456789ABCDEF";
    *out++ = '{';
    for (u32 i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10)
            *out++ = '-';
        u8 value = guid[order[i]];
        *out++ = hex[value >> 4];
        *out++ = hex[value & 15];
    }
    *out++ = '}';
    *out = 0;
}

static int cat_compare(const u16 *a, const u16 *b) {
    while (*a && wxe_uppercase(*a) == wxe_uppercase(*b))
        a++, b++;
    return (int)wxe_uppercase(*a) - (int)wxe_uppercase(*b);
}

// Only a single .cat leaf may be selected or removed. In particular never
// accept absolute paths, streams, parent components, or wildcards.
static int cat_path(CatAdmin *admin, const u16 *leaf, u16 *out) {
    if (!leaf || !*leaf || *leaf == '.' || *leaf == ' ')
        return 0;
    u32 n = 0;
    while (leaf[n]) {
        u16 c = leaf[n];
        if (n >= CAT_PATH - CAT_DIR - 1 || c < 32 || c == '/' || c == '\\' || c == ':' ||
            c == '*' || c == '?' || c == '"' || c == '<' || c == '>' || c == '|')
            return 0;
        n++;
    }
    if (n <= 4 || cat_compare(leaf + n - 4, L".cat"))
        return 0;
    memcpy(out, admin->dir, sizeof admin->dir);
    out[CAT_DIR - 1] = '\\';
    memcpy(out + CAT_DIR, leaf, (n + 1) * sizeof(u16));
    for (u32 i = CAT_DIR + n + 1; i < CAT_PATH; i++)
        out[i] = 0;
    return 1;
}

// No filesystem calls while holding the table lock. A live operation or
// HCATINFO pins its parent HCATADMIN until release.
static CatAdmin *pin_admin(uintptr_t handle) {
    CatAdmin *admin = &admins[handle & 31];
    lock();
    if (!handle || admin->id != handle)
        admin = NULL;
    else
        admin->users++;
    unlock();
    return admin;
}

static void unpin_admin(CatAdmin *admin) {
    lock();
    admin->users--;
    unlock();
}

int WIN(CryptCATAdminAcquireContext, 12)
    CryptCATAdminAcquireContext(uintptr_t *out, const u8 *subsystem, u32 flags) {
    // DRIVER_ACTION_VERIFY is the default Windows catalog subsystem.
    static const u8 driver[] = {0xc3, 0xe6, 0x50, 0xf7, 0xee, 0x38, 0xd1, 0x11,
                                0x85, 0xe5, 0, 0xc0, 0x4f, 0xc2, 0x95, 0xee};
    if (!out)
        return error(BAD_ARGUMENT);
    *out = 0;
    if (flags)
        return error(BAD_ARGUMENT);
    u16 dir[CAT_DIR];
    memcpy(dir, cat_root, sizeof cat_root);
    dir[CAT_DIR - 40] = '\\';
    cat_guid(dir + CAT_DIR - 39, subsystem ? subsystem : driver);
    lock();
    for (u32 i = 0; i < 32; i++) {
        if (admins[i].id)
            continue;
        uintptr_t handle = 0x57000000u | ((++generation & 0x3ffffu) << 5) | i;
        admins[i].id = handle;
        memcpy(admins[i].dir, dir, sizeof dir);
        unlock();
        *out = handle;
        return 1;
    }
    unlock();
    return error(NO_MEMORY);
}

int WIN(CryptCATAdminReleaseContext, 8) CryptCATAdminReleaseContext(uintptr_t handle, u32 flags) {
    CatAdmin *admin = &admins[handle & 31];
    u32 code = 0;
    lock();
    if (!handle || admin->id != handle || flags)
        code = BAD_ARGUMENT;
    else if (admin->users)
        code = 170; // ERROR_BUSY
    else
        admin->id = 0;
    unlock();
    return !code || error(code);
}

// Reserve before publishing a file so a full handle table cannot leave
// an installed catalog behind after reporting a failed add.
static CatInfo *reserve_info(CatAdmin *admin) {
    CatInfo *result = NULL;
    lock();
    for (u32 i = 0; i < 64; i++) {
        if (!cat_infos[i].owner) {
            result = &cat_infos[i];
            result->owner = admin;
            break;
        }
    }
    unlock();
    return result;
}

static uintptr_t finish_info(CatAdmin *admin, CatInfo *info, u32 code) {
    uintptr_t handle = 0;
    lock();
    if (!code) {
        handle = 0x57800000u | ((++generation & 0x1ffffu) << 6) | (u32)(info - cat_infos);
        info->id = handle;
    } else {
        if (info)
            info->owner = NULL;
        admin->users--;
    }
    unlock();
    if (code)
        SetLastError(code);
    return handle;
}

int WIN(CryptCATAdminReleaseCatalogContext, 12)
    CryptCATAdminReleaseCatalogContext(uintptr_t admin, uintptr_t handle, u32 flags) {
    CatInfo *info = &cat_infos[handle & 63];
    lock();
    if (!handle || flags || info->id != handle || info->owner->id != admin) {
        unlock();
        return error(BAD_ARGUMENT);
    }
    info->owner->users--;
    info->owner = NULL;
    info->id = 0;
    unlock();
    return 1;
}

static int info_path(uintptr_t handle, CatAdmin *owner, u16 *path) {
    CatInfo *info = &cat_infos[handle & 63];
    lock();
    int valid = handle && info->id == handle && (!owner || info->owner == owner);
    if (valid)
        memcpy(path, info->path, sizeof info->path);
    unlock();
    return valid;
}

int WIN(CryptCATCatalogInfoFromContext, 12)
    CryptCATCatalogInfoFromContext(uintptr_t handle, PublicCatInfo *out, u32 flags) {
    if (flags || !out || out->size != sizeof *out || !info_path(handle, NULL, out->path))
        return error(BAD_ARGUMENT);
    return 1;
}

static u32 cat_io_error(void) {
    u32 code = GetLastError();
    return code ? code : 5;
}

static int cat_directory(const u16 *dir) {
    if (CreateDirectoryW(dir, NULL))
        return 1;
    u32 attrs = GetFileAttributesW(dir);
    return attrs != UINT32_MAX && (attrs & 0x10);
}

static u32 cat_verified(const u16 *path, Blob *file, Bytes *members) {
    Catalog *metadata = NULL;
    u32 code = load_file(path, file, ENCODED_LIMIT);
    if (!code)
        code = catalog_data(*file, &metadata, members);
    free(metadata);
    if (!code)
        code = wxe_trust_catalog((Bytes){file->data, file->count});
    return code;
}

static u32 cat_save(CatAdmin *admin, const u16 *path, const Blob *file) {
    if (!cat_directory(cat_root) || !cat_directory(admin->dir))
        return cat_io_error();
    // Reinstallation of the same bytes is idempotent. Do not silently
    // replace a different catalog under an existing name.
    if (GetFileAttributesW(path) != UINT32_MAX) {
        Blob prior = {0};
        u32 code = load_file(path, &prior, ENCODED_LIMIT);
        if (!code && (file->count != prior.count || memcmp(file->data, prior.data, prior.count)))
            code = 183;
        free(prior.data);
        return code;
    }
    u16 temp[CAT_PATH];
    u8 guid[16];
    if (CoCreateGuid(guid))
        return 31;
    memcpy(temp, admin->dir, sizeof admin->dir);
    temp[CAT_DIR - 1] = '\\';
    cat_guid(temp + CAT_DIR, guid);
    memcpy(temp + CAT_DIR + 38, L".tmp", 10);
    uintptr_t dest = CreateFileW(temp, 0x40000000u, 0, NULL, 1, 0, 0);
    if (dest == UINTPTR_MAX)
        return cat_io_error();
    u32 code = 0;
    for (u32 pos = 0; pos < file->count;) {
        u32 written = 0, n = file->count - pos;
        if (n > 65536)
            n = 65536;
        if (!WriteFile(dest, file->data + pos, n, &written, NULL) || !written || written > n) {
            code = 29;
            break;
        }
        pos += written;
    }
    if (!CloseHandle(dest) && !code)
        code = 29;
    if (!code && !MoveFileExW(temp, path, 0))
        code = cat_io_error();
    if (code)
        DeleteFileW(temp);
    return code;
}

uintptr_t WIN(CryptCATAdminAddCatalog, 16)
    CryptCATAdminAddCatalog(uintptr_t handle, const u16 *path, const u16 *selected, u32 flags) {
    CatAdmin *admin = pin_admin(handle);
    if (!admin)
        return error(BAD_ARGUMENT);
    CatInfo *info = reserve_info(admin);
    if (!info)
        return finish_info(admin, info, NO_MEMORY);
    if (flags || !path || !*path)
        return finish_info(admin, info, flags == 1 ? 50 : BAD_ARGUMENT);
    u16 name[43];
    if (!selected) {
        u8 guid[16];
        if (CoCreateGuid(guid))
            return finish_info(admin, info, 31);
        cat_guid(name, guid);
        memcpy(name + 38, L".cat", 10);
        selected = name;
    }
    if (!cat_path(admin, selected, info->path))
        return finish_info(admin, info, BAD_ARGUMENT);
    Blob file = {0};
    u32 code = cat_verified(path, &file, NULL);
    if (!code)
        code = cat_save(admin, info->path, &file);
    free(file.data);
    return finish_info(admin, info, code);
}

int WIN(CryptCATAdminRemoveCatalog, 12)
    CryptCATAdminRemoveCatalog(uintptr_t handle, const u16 *name, u32 flags) {
    CatAdmin *admin = pin_admin(handle);
    if (!admin)
        return error(BAD_ARGUMENT);
    u16 path[CAT_PATH];
    u32 code = BAD_ARGUMENT;
    if (!flags && cat_path(admin, name, path))
        code = DeleteFileW(path) ? 0 : cat_io_error();
    unpin_admin(admin);
    return !code || error(code);
}

// A lookup is a membership query only. Consumers must still verify the
// requested file's digest. Read the actual signed index from disk so the
// result also reflects changes made by another process or ABI.
static int cat_contains(const u16 *path, const u8 *hash, u32 length) {
    Blob file = {0};
    Bytes members;
    int found = 0;
    if (!cat_verified(path, &file, &members)) {
        while (members.n) {
            Bytes item, key;
            if (!der(&members, 0x30, &item, NULL) || !der(&item, 4, &key, NULL))
                break;
            if (key.n == length && !memcmp(key.p, hash, length)) {
                found = 1;
                break;
            }
        }
    }
    free(file.data);
    return found;
}

uintptr_t WIN(CryptCATAdminEnumCatalogFromHash, 20)
    CryptCATAdminEnumCatalogFromHash(uintptr_t handle, const u8 *hash, u32 length, u32 flags,
                                    const uintptr_t *previous) {
    if (!hash || (length != 20 && length != 32) || flags)
        return error(BAD_ARGUMENT);
    CatAdmin *admin = pin_admin(handle);
    if (!admin)
        return error(BAD_ARGUMENT);
    CatInfo *info = reserve_info(admin);
    if (!info)
        return finish_info(admin, info, NO_MEMORY);
    u16 after[CAT_PATH], path[CAT_PATH];
    if (previous && !info_path(*previous, admin, after))
        return finish_info(admin, info, BAD_ARGUMENT);
    memcpy(path, admin->dir, sizeof admin->dir);
    memcpy(path + CAT_DIR - 1, L"\\*.cat", 14);
    struct {
        u32 attrs, fields[10];
        u16 name[260], alternate[14];
    } data;
    _Static_assert(sizeof(data) == 592, "WIN32_FIND_DATAW");
    uintptr_t search = FindFirstFileW(path, &data);
    u32 code = 1168; // ERROR_NOT_FOUND
    if (search != UINTPTR_MAX) {
        do {
            if (data.attrs & 0x10 || !cat_path(admin, data.name, path) ||
                (previous && cat_compare(path, after) <= 0) || (!code && cat_compare(path, info->path) >= 0))
                continue;
            if (cat_contains(path, hash, length)) {
                memcpy(info->path, path, sizeof path);
                code = 0;
            }
        } while (FindNextFileW(search, &data));
        u32 last = GetLastError();
        FindClose(search);
        if (last && last != 18) // ERROR_NO_MORE_FILES
            code = last;
    } else {
        u32 last = GetLastError();
        if (last && last != 2 && last != 3 && last != 18)
            code = last;
    }
    return finish_info(admin, info, code);
}
