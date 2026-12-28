// SPDX-License-Identifier: MIT
// PE32+: requests about accounts, access lists, power and logs that programs
// load on demand. There is no domain, no WebDAV and no log to export.
#include "calls64.h"
enum { UNSUPPORTED = 50, BAD_ARG = 87, BAD_ACL = 1336, NO_SITE = 1919, OOM = 8, NOT_DONE = 0x80004001u, WRONG_ARG = 0x80070057u };
typedef struct { u8 revision, zero; u16 bytes, count, zero2; } Acl;
typedef struct {
    u32 rights, mode, inheritance;
    void *multiple;
    u32 operation, form, type;
    const u8 *sid;
} ExplicitAccess;
_Static_assert(sizeof(Acl) == 8 && sizeof(ExplicitAccess) == 48, "access list layouts");
int IsValidSid(const void *);
u32 GetLengthSid(const void *);
void *LocalAlloc(u32, size_t);
u32 CreateStdAccessibleObject(Handle, int32_t, const void *, void **);
uintptr_t RegisterSuspendResumeNotification(uintptr_t, u32);
int UnregisterSuspendResumeNotification(uintptr_t);
DISPATCH_IMPORT u32 RegCreateKeyExW(uintptr_t, const u16 *, u32, const u16 *, u32, u32, const void *, uintptr_t *, u32 *);
DISPATCH_IMPORT u32 RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
DISPATCH_IMPORT u32 RegCloseKey(uintptr_t);

// ---- ADVAPI32 ----
// The entries that were set on the object itself, with their accounts behind
// them in one block for LocalFree.
EXPORT u32 GetExplicitEntriesFromAclW(const Acl *acl, u32 *count, ExplicitAccess **out) {
    enum { ALLOW = 0, DENY = 1, INHERITED = 0x10, GRANT_ACCESS = 1, DENY_ACCESS = 3 };
    if (!count || !out) return BAD_ARG;
    *count = 0, *out = NULL;
    if (!acl) return 0;
    if (acl->bytes < sizeof *acl) return BAD_ACL;
    const u8 *end = (const u8 *)acl + acl->bytes;
    ExplicitAccess *list = NULL;
    u8 *names = NULL;
    u32 found = 0;
    for (int fill = 0; fill < 2; ++fill) {
        const u8 *ace = (const u8 *)(acl + 1);
        size_t bytes = 0;
        found = 0;
        for (u32 i = 0; i < acl->count; ++i) {
            if (end - ace < 8) return BAD_ACL; // only while counting, nothing is held yet
            u32 length = ace[2] | (u32)ace[3] << 8;
            if (length < 8 || length > (size_t)(end - ace)) return BAD_ACL;
            if (ace[0] <= DENY && !(ace[1] & INHERITED)) {
                const u8 *sid = ace + 8;
                if (length < 16 || length < 16 + 4u * sid[1] || !IsValidSid(sid)) return BAD_ACL;
                u32 size = GetLengthSid(sid);
                if (fill) {
                    __builtin_memcpy(names, sid, size);
                    list[found] = (ExplicitAccess){.rights = *(const u32 *)(const void *)(ace + 4),
                                                   .mode = ace[0] == ALLOW ? GRANT_ACCESS : DENY_ACCESS,
                                                   .inheritance = ace[1] & 15u, .sid = names};
                    names += size;
                }
                bytes += sizeof *list + size;
                ++found;
            }
            ace += length;
        }
        if (fill || !found) break;
        if (!(list = LocalAlloc(0, bytes))) return OOM;
        names = (u8 *)(list + found);
    }
    *count = found;
    *out = list;
    return 0;
}
EXPORT int LogonUserW(const u16 *user, const u16 *domain, const u16 *password, u32 kind, u32 provider, Handle *token) {
    (void)domain, (void)password, (void)kind, (void)provider;
    if (token) *token = 0;
    return fail_with(user && token ? UNSUPPORTED : BAD_ARG); // passwords are asked by the desktop only
}
EXPORT int CredMarshalCredentialW(u32 kind, const void *credential, u16 **out) {
    (void)kind;
    if (out) *out = NULL;
    return fail_with(credential && out ? UNSUPPORTED : BAD_ARG);
}
EXPORT int CredUnmarshalCredentialW(const u16 *text, u32 *kind, void **out) {
    if (out) *out = NULL;
    return (void)text, (void)kind, fail_with(BAD_ARG); // no such text was ever made
}
static u16 *wide(const char *text, int bytes, int *units) {
    int n = MultiByteToWideChar(0, 0, text, bytes, NULL, 0);
    u16 *out = n > 0 ? malloc((size_t)n * sizeof *out) : NULL;
    if (out) *units = MultiByteToWideChar(0, 0, text, bytes, out, n);
    return out;
}
// Sets the unnamed value of a key, which is made when it is missing.
EXPORT u32 RegSetValueA(uintptr_t key, const char *below, u32 type, const char *data, u32 bytes) {
    (void)bytes; // the text counts up to its end
    if (type != 1 || !data) return BAD_ARG;
    int units, name_units;
    u16 *text = wide(data, -1, &units), *name = below && *below ? wide(below, -1, &name_units) : NULL;
    u32 error = !text || (below && *below && !name) ? OOM : 0;
    uintptr_t at = key;
    if (!error && name) error = RegCreateKeyExW(key, name, 0, NULL, 0, 0x20006, NULL, &at, NULL);
    if (!error) {
        error = RegSetValueExW(at, NULL, 0, 1, text, (u32)units * 2);
        if (name) RegCloseKey(at);
    }
    free(text);
    free(name);
    return error;
}
// No file is encrypted, so it already is what the caller wants.
int GetFileAttributesW(const u16 *);
EXPORT int DecryptFileW(const u16 *name, u32 reserved) {
    if (!name || reserved) return fail_with(BAD_ARG);
    return GetFileAttributesW(name) != -1;
}

// ---- NETAPI32 ----
EXPORT u32 DsGetSiteNameW(const u16 *computer, u16 **out) {
    (void)computer;
    if (!out) return BAD_ARG;
    *out = NULL;
    return NO_SITE;
}
EXPORT u32 NetUserModalsGet(const u16 *server, u32 level, void **out) {
    (void)server;
    if (out) *out = NULL;
    return !out ? BAD_ARG : level > 3 ? 124 : UNSUPPORTED; // ERROR_INVALID_LEVEL
}
EXPORT u32 NetUserChangePassword(const u16 *domain, const u16 *user, const u16 *old, const u16 *next) {
    return (void)domain, (void)user, (void)old, (void)next, UNSUPPORTED;
}
EXPORT u32 NetValidatePasswordPolicy(const u16 *server, void *qualifier, u32 kind, void *in, void **out) {
    (void)server, (void)qualifier, (void)kind, (void)in;
    if (out) *out = NULL;
    return out ? UNSUPPORTED : BAD_ARG;
}
EXPORT u32 NetValidatePasswordPolicyFree(void **out) {
    if (out) *out = NULL;
    return 0;
}
EXPORT u32 DavGetUNCFromHTTPPath(const u16 *url, u16 *out, u32 *size) { return url && size ? (void)out, UNSUPPORTED : BAD_ARG; }
EXPORT u32 DavFlushFile(Handle file) { return (void)file, UNSUPPORTED; }
EXPORT u32 DavGetExtendedError(Handle file, u32 *error, u16 *text, u32 *size) {
    return (void)file, (void)error, (void)text, (void)size, UNSUPPORTED;
}

// ---- POWRPROF, WEVTAPI, OLEACC, SHELL32 ----
EXPORT u32 PowerRegisterSuspendResumeNotification(u32 flags, uintptr_t recipient, uintptr_t *out) {
    if (!out || flags != 2) return BAD_ARG; // only DEVICE_NOTIFY_CALLBACK, as on Windows
    *out = RegisterSuspendResumeNotification(recipient, flags);
    return *out ? 0 : OOM;
}
EXPORT u32 PowerUnregisterSuspendResumeNotification(uintptr_t token) { return UnregisterSuspendResumeNotification(token) ? 0 : 6; }
EXPORT int EvtExportLog(Handle session, const u16 *path, const u16 *query, const u16 *target, u32 flags) {
    return (void)session, (void)path, (void)query, (void)flags, fail_with(target ? UNSUPPORTED : BAD_ARG);
}
EXPORT u32 CreateStdAccessibleProxyW(Handle window, const u16 *class_name, int32_t object, const void *iid, void **out) {
    return (void)class_name, CreateStdAccessibleObject(window, object, iid, out);
}
EXPORT u32 SHGetDataFromIDListW(void *folder, const void *item, int format, void *out, int bytes) {
    return (void)format, (void)bytes, folder && item && out ? NOT_DONE : WRONG_ARG;
}
EXPORT u32 SHSetTemporaryPropertyForItem(void *item, const void *key, const void *value) {
    return item && key && value ? NOT_DONE : WRONG_ARG;
}
