// SPDX-License-Identifier: MIT
// Flat AppModel functions about the packages of the user and of this process.
#include "appmodel.h"
#include "package_identity.h"

enum { INVALID = 87, SMALL = 122, NOT_FOUND = 1168, NO_PACKAGE = 15700, NO_APPLICATION = 15703 };

int WIN(GetPackagesByPackageFamily, 20)
    GetPackagesByPackageFamily(const u16 *family, u32 *count, u16 **names, u32 *units, u16 *buffer) {
    PackageSearch s = {.family = family, .split = package_family_split(family)};
    if (!s.split || !count || !units || (*count && !names) || (*units && !buffer))
        return INVALID;
    int err = package_find(&s);
    if (!err) {
        if (*count < s.count || *units < s.units)
            err = SMALL;
        *count = s.count;
        *units = s.units;
    }
    for (PackageEntry *m = err ? NULL : s.head; m; m = m->next) {
        *names++ = buffer;
        __builtin_memcpy(buffer, m->name, m->length * 2);
        buffer += m->length;
    }
    package_free(s.head);
    return err;
}

// Of what the filters can name, only main packages are ever registered. Parts
// such as resources, optional packages and bundles are not.
int WIN(FindPackagesByPackageFamily, 28) FindPackagesByPackageFamily(const u16 *family, u32 filters, u32 *count, u16 **names,
                                                                     u32 *units, u16 *buffer, u32 *properties) {
    enum { HEAD = 0x10, DIRECT = 0x20, RESOURCE = 0x40, BUNDLE = 0x80, OPTIONAL_ = 0x20000 };
    if (!package_family_split(family) || !count || !units || (*count && !names) || (*units && !buffer) ||
        !(filters & (HEAD | DIRECT | RESOURCE | BUNDLE | OPTIONAL_)))
        return INVALID;
    if (!(filters & HEAD)) return *count = *units = 0;
    int err = GetPackagesByPackageFamily(family, count, names, units, buffer);
    for (u32 i = 0; !err && properties && i < *count; ++i) properties[i] = 0;
    return err;
}

static int give(u32 *len, u16 *out, const u16 *value) {
    u32 available = *len, need = package_length(value) + 1;
    *len = need;
    if (available < need)
        return SMALL;
    __builtin_memcpy(out, value, need * 2);
    return 0;
}
static int own(u32 *len, const void *out, const PackageIdentity **p) {
    if (!len || (*len && !out))
        return INVALID;
    return (*p = package_current()) ? 0 : NO_PACKAGE;
}
int WIN(GetCurrentPackageFamilyName, 8) GetCurrentPackageFamilyName(u32 *len, u16 *name) {
    const PackageIdentity *p;
    int err = own(len, name, &p);
    return err ? err : give(len, name, p->family);
}
int WIN(GetCurrentPackageFullName, 8) GetCurrentPackageFullName(u32 *len, u16 *name) {
    const PackageIdentity *p;
    int err = own(len, name, &p);
    return err ? err : give(len, name, p->full);
}
int WIN(GetCurrentPackagePath, 8) GetCurrentPackagePath(u32 *len, u16 *path) {
    const PackageIdentity *p;
    int err = own(len, path, &p);
    return err ? err : give(len, path, p->root);
}
int WIN(GetCurrentApplicationUserModelId, 8) GetCurrentApplicationUserModelId(u32 *len, u16 *name) {
    const PackageIdentity *p;
    int err = own(len, name, &p);
    return err ? err : p->application[0] ? give(len, name, p->application) : NO_APPLICATION;
}
// The same questions about the process behind a handle.
#ifdef _M_IX86
int __stdcall QueryFullProcessImageNameW(uintptr_t, u32, u16 *, u32 *);
u32 __stdcall GetLastError(void);
#else
int QueryFullProcessImageNameW(uintptr_t, u32, u16 *, u32 *);
__declspec(dllimport) u32 GetLastError(void);
#endif
enum { FAMILY, FULL, APPLICATION };
static int of_process(uintptr_t process, u32 *len, u16 *out, int what) {
    u16 path[1024];
    u32 n = 1024;
    if (!len || (*len && !out))
        return INVALID;
    if (!QueryFullProcessImageNameW(process, 0, path, &n))
        return (int)GetLastError();
    PackageIdentity *p = package_of(path, n);
    if (!p)
        return NO_PACKAGE;
    const u16 *value = what == FAMILY ? p->family : what == FULL ? p->full : p->application;
    int err = *value ? give(len, out, value) : NO_APPLICATION;
    free(p);
    return err;
}
int WIN(GetPackageFamilyName, 12) GetPackageFamilyName(uintptr_t process, u32 *len, u16 *name) {
    return of_process(process, len, name, FAMILY);
}
int WIN(GetPackageFullName, 12) GetPackageFullName(uintptr_t process, u32 *len, u16 *name) {
    return of_process(process, len, name, FULL);
}
int WIN(GetApplicationUserModelId, 12) GetApplicationUserModelId(uintptr_t process, u32 *len, u16 *name) {
    return of_process(process, len, name, APPLICATION);
}
int WIN(GetPackagePathByFullName, 12) GetPackagePathByFullName(const u16 *full, u32 *len, u16 *path) {
    const PackageSearch any = {0};
    if (!full || !len || (*len && !path) || !package_match(&any, full, package_length(full)))
        return INVALID;
    u16 root[260];
    int err = package_value(full, L"PackageRootFolder", root, 260);
    return err == 2 ? NOT_FOUND : err ? err : give(len, path, root);
}

static u8 *place(u8 *at, u16 **field, const u16 *text) {
    u32 bytes = (package_length(text) + 1) * 2;
    *field = (u16 *)at;
    __builtin_memcpy(at, text, bytes);
    return at + bytes;
}
int WIN(GetCurrentPackageId, 8) GetCurrentPackageId(u32 *len, void *buffer) {
    typedef struct {
        u32 reserved, architecture;
        uint64_t version;
        u16 *name, *publisher, *resource, *publisher_id;
    } PackageId;
    const PackageIdentity *p;
    int err = own(len, buffer, &p);
    if (err)
        return err;
    u32 available = *len;
    *len = sizeof(PackageId) + 2 * (package_length(p->name) + package_length(p->publisher) +
                                    package_length(p->resource) + package_length(p->publisher_id) + 4);
    if (available < *len)
        return SMALL;
    PackageId id = {0, p->architecture, p->version, NULL, NULL, NULL, NULL};
    u8 *at = (u8 *)buffer + sizeof id;
    at = place(at, &id.name, p->name);
    at = place(at, &id.publisher, p->publisher);
    at = place(at, &id.resource, p->resource);
    place(at, &id.publisher_id, p->publisher_id);
    __builtin_memcpy(buffer, &id, sizeof id);
    return 0;
}

#ifdef _WIN64
// Rules of the application model for the process behind a token. Tokens are
// always of the caller's user, and a package runs as a desktop program.
enum { CLASSIC_DESKTOP = 1, PACKAGED_DESKTOP = 3 };
static int policy(uintptr_t token, int *out, int value) {
    if (!token || !out) return INVALID;
    *out = value;
    return 0;
}
int WIN(AppPolicyGetProcessTerminationMethod, 8) AppPolicyGetProcessTerminationMethod(uintptr_t token, int *out) { return policy(token, out, 0); } // ExitProcess
int WIN(AppPolicyGetThreadInitializationType, 8) AppPolicyGetThreadInitializationType(uintptr_t token, int *out) { return policy(token, out, 0); } // none
int WIN(AppPolicyGetShowDeveloperDiagnostic, 8) AppPolicyGetShowDeveloperDiagnostic(uintptr_t token, int *out) { return policy(token, out, 1); }  // show it
int WIN(AppPolicyGetClrCompat, 8) AppPolicyGetClrCompat(uintptr_t token, int *out) {
    return policy(token, out, package_current() ? PACKAGED_DESKTOP : CLASSIC_DESKTOP);
}
int WIN(GetCurrentPackageInfo, 8) GetCurrentPackageInfo(u32 flags, u32 *len, void *buffer, u32 *count) {
    const PackageIdentity *p;
    (void)flags, (void)count;
    int err = own(len, buffer, &p);
    return err ? err : 50; // not available for a package yet
}
#endif
