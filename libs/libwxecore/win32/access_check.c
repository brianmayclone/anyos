// SPDX-License-Identifier: MIT
// AccessCheck: what the owner, the access list and the label of a descriptor
// grant to an impersonation token. It answers a question about a descriptor.
// Whether a file or key really opens is still decided by anyOS alone.
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#endif

DISPATCH_IMPORT void __stdcall SetLastError(u32);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
int __stdcall OpenProcessToken(uintptr_t, u32, uintptr_t *);
int __stdcall DuplicateTokenEx(uintptr_t, u32, const void *, u32, u32, uintptr_t *);
int __stdcall SetThreadToken(const uintptr_t *, uintptr_t);
int __stdcall GetTokenInformation(uintptr_t, u32, void *, u32, u32 *);
int __stdcall IsValidSid(const u8 *);
int __stdcall EqualSid(const u8 *, const u8 *);
int __stdcall IsValidAcl(const void *);
int __stdcall IsValidSecurityDescriptor(const void *);
int __stdcall GetAce(const void *, u32, void **);
int __stdcall GetSecurityDescriptorOwner(const void *, void **, int *);
int __stdcall GetSecurityDescriptorGroup(const void *, void **, int *);
int __stdcall GetSecurityDescriptorDacl(const void *, int *, void **, int *);
int __stdcall GetSecurityDescriptorSacl(const void *, int *, void **, int *);
void __stdcall MapGenericMask(u32 *, const u32 *);

enum {
    TOKEN_USER = 1, TOKEN_GROUPS = 2, TOKEN_TYPE = 8, TOKEN_RESTRICTED_SIDS = 11, TOKEN_INTEGRITY = 25,
    ALLOW = 0, DENY = 1, ALLOW_OBJECT = 5, DENY_OBJECT = 6, DENY_CALLBACK = 10, LABEL = 17,
    INHERIT_ONLY = 8, ENABLED = 4, DENY_ONLY = 16,
    DELETE = 0x10000, READ_CONTROL = 0x20000, WRITE_DAC = 0x40000, WRITE_OWNER = 0x80000,
    SYSTEM_SECURITY = 0x01000000, MAXIMUM_ALLOWED = 0x02000000, MEDIUM = 0x2000
};
#define GENERIC 0xf0000000u
typedef struct {
    const u8 *sid;
    u32 attributes;
} Identity;
typedef struct {
    u32 count;
    Identity entries[];
} Identities;
typedef struct {
    uintptr_t user[8], groups[40], only[40];
    u32 restricted, integrity;
} Subject;

static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static int describe(uintptr_t token, Subject *s) {
    u32 type, n;
    uintptr_t label[8];
    if (!GetTokenInformation(token, TOKEN_TYPE, &type, sizeof type, &n)) return 0;
    if (type != 2) return fail(1309); // ERROR_NO_IMPERSONATION_TOKEN
    if (!GetTokenInformation(token, TOKEN_USER, s->user, sizeof s->user, &n) ||
        !GetTokenInformation(token, TOKEN_GROUPS, s->groups, sizeof s->groups, &n) ||
        !GetTokenInformation(token, TOKEN_RESTRICTED_SIDS, s->only, sizeof s->only, &n) ||
        !GetTokenInformation(token, TOKEN_INTEGRITY, label, sizeof label, &n)) return 0;
    s->restricted = ((Identities *)s->only)->count;
#ifndef _M_IX86
    int __stdcall IsTokenRestricted(uintptr_t); // even without a known SID
    s->restricted |= IsTokenRestricted(token);
#endif
    s->integrity = *(const u32 *)(((Identity *)label)->sid + 8);
    return 1;
}
static int listed(const uintptr_t *list, const u8 *sid, u32 wanted) {
    const Identities *ids = (const Identities *)list;
    for (u32 i = 0; i < ids->count; ++i)
        if ((ids->entries[i].attributes & wanted) && EqualSid(ids->entries[i].sid, sid)) return 1;
    return 0;
}
// A SID that is only there to deny does not grant anything.
static int holds(const Subject *s, const u8 *sid, int denies, int second) {
    if (second) return listed(s->only, sid, ENABLED);
    const Identity *user = (const Identity *)s->user;
    if (EqualSid(user->sid, sid)) return denies || !(user->attributes & DENY_ONLY);
    return listed(s->groups, sid, denies ? ENABLED | DENY_ONLY : ENABLED);
}
// The first entry that names a right decides it. Entries of unknown types
// cannot grant.
static u32 walk(const Subject *s, const void *list, u32 entries, const u8 *owner, const u32 *map, int second) {
    static const u32 owner_rights[] = {0x101, 3u << 24, 4}; // S-1-3-4
    u32 granted = 0, denied = 0, named = 0;
    int owns = holds(s, owner, 0, second);
    for (u32 i = 0; i < entries; ++i) {
        u8 *ace;
        if (!GetAce(list, i, (void **)&ace)) return 0;
        named |= ace[0] <= DENY && !(ace[1] & INHERIT_ONLY) && EqualSid(ace + 8, (const u8 *)owner_rights);
    }
    if (owns && !named) granted = READ_CONTROL | WRITE_DAC;
    for (u32 i = 0; i < entries; ++i) {
        u8 *ace;
        if (!GetAce(list, i, (void **)&ace)) return 0;
        u32 bytes = ace[2] | (u32)ace[3] << 8, at = 8;
        int denies = ace[0] == DENY || ace[0] == DENY_OBJECT || ace[0] == DENY_CALLBACK;
        if ((ace[1] & INHERIT_ONLY) || (!denies && ace[0] != ALLOW && ace[0] != ALLOW_OBJECT)) continue;
        if (ace[0] == ALLOW_OBJECT || ace[0] == DENY_OBJECT) {
            u32 flags = bytes >= 12 ? *(const u32 *)(ace + 8) : 0;
            if (!denies && (flags & 1)) continue; // grants a part of the object
            at = 12 + (flags & 1 ? 16 : 0) + (flags & 2 ? 16 : 0);
        }
        if (bytes < at + 8 || !IsValidSid(ace + at) || bytes < at + 8 + 4u * ace[at + 1]) return 0;
        if (!holds(s, ace + at, denies, second) && !(owns && EqualSid(ace + at, (const u8 *)owner_rights))) continue;
        u32 mask = *(const u32 *)(ace + 4);
        MapGenericMask(&mask, map);
        if (denies) denied |= mask & ~granted;
        else granted |= mask & ~denied;
    }
    return granted;
}
// Rights that the label of the object takes from a token below it
static u32 above(const void *list, u32 entries, u32 integrity, const u32 *map) {
    u32 level = MEDIUM, policy = 1, taken = 0;
    for (u32 i = 0; i < entries; ++i) {
        u8 *ace;
        if (!GetAce(list, i, (void **)&ace)) return ~0u;
        if (ace[0] != LABEL || (ace[1] & INHERIT_ONLY)) continue;
        policy = *(const u32 *)(ace + 4);
        level = *(const u32 *)(ace + 16);
        break;
    }
    if (integrity >= level) return 0;
    if (policy & 1) taken |= (map[1] & ~(map[0] | map[2])) | DELETE | WRITE_DAC | WRITE_OWNER;
    if (policy & 2) taken |= map[0] & ~(map[1] | map[2]);
    if (policy & 4) taken |= map[2] & ~(map[0] | map[1]);
    return taken;
}

int WIN(AccessCheck, 32) AccessCheck(const void *descriptor, uintptr_t token, u32 access, const u32 *map, u32 *set,
                                     u32 *bytes, u32 *granted, int *status) {
    enum { SET_BYTES = 20 }; // PRIVILEGE_SET with room for one entry
    Subject s;
    void *owner, *group, *dacl = NULL, *sacl = NULL;
    int inferred, listed_rights, labelled;
    if (!map || !bytes || !granted || !status) return fail(998);
    if (access & GENERIC) return fail(1360); // ERROR_GENERIC_NOT_MAPPED
    if (!describe(token, &s)) return 0;
    if (!IsValidSecurityDescriptor(descriptor)) return fail(1338);
    if (!GetSecurityDescriptorOwner(descriptor, &owner, &inferred) ||
        !GetSecurityDescriptorGroup(descriptor, &group, &inferred) ||
        !GetSecurityDescriptorDacl(descriptor, &listed_rights, &dacl, &inferred) ||
        !GetSecurityDescriptorSacl(descriptor, &labelled, &sacl, &inferred)) return 0;
    if (!owner || !group) return fail(1338); // ERROR_INVALID_SECURITY_DESCR
    if (!listed_rights) dacl = NULL;
    if (!labelled) sacl = NULL;
    if ((dacl && !IsValidAcl(dacl)) || (sacl && !IsValidAcl(sacl))) return fail(1336);
    if (*bytes < SET_BYTES || !set) return *bytes = SET_BYTES, fail(122);
    for (u32 i = 0; i < SET_BYTES / 4; ++i) set[i] = 0; // no privilege was needed

    // Without a list everybody has every right.
    u32 rights = map[3] | DELETE | READ_CONTROL | WRITE_DAC | WRITE_OWNER | (access & 0x1fffff);
    if (dacl) {
        u32 entries = ((const u16 *)dacl)[2];
        rights = walk(&s, dacl, entries, owner, map, 0);
        if (s.restricted) rights &= walk(&s, dacl, entries, owner, map, 1);
    }
    rights &= ~above(sacl, sacl ? ((const u16 *)sacl)[2] : 0, s.integrity, map);
    u32 wanted = access & ~(u32)MAXIMUM_ALLOWED;
    int maximum = wanted != access;
    *status = !(wanted & ~rights) && (!maximum || rights);
    *granted = !*status ? 0 : maximum ? rights : wanted;
    if (!*status) SetLastError(wanted & SYSTEM_SECURITY ? 1314 : 5);
    return 1;
}

int WIN(ImpersonateSelf, 4) ImpersonateSelf(u32 level) {
    enum { DUPLICATE = 2, IMPERSONATE = 4, QUERY = 8 };
    uintptr_t process, thread;
    if (level > 3) return fail(87);
    if (!OpenProcessToken(UINTPTR_MAX, DUPLICATE, &process)) return 0;
    int ok = DuplicateTokenEx(process, IMPERSONATE | QUERY, NULL, level, 2, &thread);
    if (ok) {
        ok = SetThreadToken(NULL, thread);
        CloseHandle(thread);
    }
    CloseHandle(process);
    return ok;
}
