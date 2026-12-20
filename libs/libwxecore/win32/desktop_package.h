// SPDX-License-Identifier: MIT
// Read-only compatibility metadata for one offline-provisioned desktop app.
// Never use this user-mode information for access control or code integrity.
#pragma once
#include <bearssl_hash.h>
__declspec(dllimport) u32 GetModuleFileNameW(uintptr_t, u16 *, u32);
__declspec(dllimport) uintptr_t CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
__declspec(dllimport) int GetFileSizeEx(uintptr_t, int64_t *);
__declspec(dllimport) int ReadFile(uintptr_t, void *, u32, u32 *, void *);
__declspec(dllimport) int CloseHandle(uintptr_t);

static int matches_file(const u16 *path, const u8 expected[32]) {
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return 0;
    int64_t left = 0;
    u8 *buf = malloc(65536);
    int ok = buf && GetFileSizeEx(file, &left) && left > 0;
    br_sha256_context hash;
    br_sha256_init(&hash);
    while (ok && left) {
        u32 count = left > 65536 ? 65536 : (u32)left, got = 0;
        ok = ReadFile(file, buf, count, &got, NULL) && got && got <= count;
        if (ok) {
            br_sha256_update(&hash, buf, got);
            left -= got;
        }
    }
    free(buf);
    CloseHandle(file);
    if (!ok)
        return 0;
    u8 actual[32];
    br_sha256_out(&hash, actual);
    for (unsigned i = 0; i < 32; ++i)
        if (actual[i] != expected[i])
            return 0;
    return 1;
}

static int current_desktop_app(void) {
    // Per-process result. Concurrent first queries may independently verify.
    static int state;
    int result = __atomic_load_n(&state, __ATOMIC_ACQUIRE);
    if (!result) {
        u16 path[1024];
        u32 n = GetModuleFileNameW(0, path, 1024);
        int valid = n && n < 1024 && (n + 1) * 2 == sizeof msix_image &&
                    equal_part(path, msix_image, n) &&
                    matches_file(msix_manifest, msix_manifest_digest) &&
                    matches_file(msix_image, msix_image_digest);
        if (__atomic_compare_exchange_n(&state, &result, valid ? 1 : -1, 0,
                                        __ATOMIC_RELEASE, __ATOMIC_RELAXED))
            return valid;
    }
    return result == 1;
}
static int current_app_string(u32 *len, u16 *out, const u16 *value, u32 count) {
    if (!len || (*len && !out))
        return INVALID;
    if (!current_desktop_app())
        return NO_PACKAGE;
    u32 available = *len;
    *len = count;
    if (available < count)
        return SMALL;
    __builtin_memcpy(out, value, count * 2);
    return 0;
}
static int current_app_id(u32 *len, void *out) {
    typedef struct {
        u32 reserved, architecture;
        uint64_t version;
        u16 *name, *publisher, *resource, *publisher_id;
    } PackageId;
    if (!len || (*len && !out))
        return INVALID;
    if (!current_desktop_app())
        return NO_PACKAGE;
    u32 available = *len;
    *len = sizeof(PackageId) + sizeof msix_name + sizeof msix_publisher + 2 + sizeof msix_publisher_id;
    if (available < *len)
        return SMALL;
    u8 *p = (u8 *)out + sizeof(PackageId);
    PackageId id = {0, 9, msix_version, (u16 *)p, NULL, NULL, NULL};
    __builtin_memcpy(p, msix_name, sizeof msix_name);
    p += sizeof msix_name;
    id.publisher = (u16 *)p;
    __builtin_memcpy(p, msix_publisher, sizeof msix_publisher);
    p += sizeof msix_publisher;
    id.resource = (u16 *)p;
    p[0] = p[1] = 0;
    id.publisher_id = (u16 *)(p + 2);
    __builtin_memcpy(p + 2, msix_publisher_id, sizeof msix_publisher_id);
    __builtin_memcpy(out, &id, sizeof id);
    return 0;
}
