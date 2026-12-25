// SPDX-License-Identifier: MIT
// Administration of accounts, groups, shares and directory services. anyOS
// manages its accounts itself, so these calls change nothing and say so. Local
// groups and shares are not visible to Windows programs, and there is no domain.
#include "dispatcher.h"
typedef const u16 *Name;
enum {
    NOT_SUPPORTED = 50, NO_DOMAIN = 1355, NO_GROUP = 2220, NO_SHARE = 2310,
    NT_NOT_SUPPORTED = (int)0xc00000bb, NT_NO_MORE_ENTRIES = (int)0x8000001a,
    ADS_BAD_PATH = (int)0x80005000, INVALID_POINTER = (int)0x80004003,
};

u32 WIN(NetUserAdd, 16) NetUserAdd(Name server, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)level, (void)info, (void)wrong;
    return NOT_SUPPORTED;
}
u32 WIN(NetUserDel, 8) NetUserDel(Name server, Name user) {
    (void)server, (void)user;
    return NOT_SUPPORTED;
}
u32 WIN(NetUserSetInfo, 20) NetUserSetInfo(Name server, Name user, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)user, (void)level, (void)info, (void)wrong;
    return NOT_SUPPORTED;
}
static u32 no_list(void **out, u32 *read, u32 *total) {
    if (out) *out = NULL;
    if (read) *read = 0;
    if (total) *total = 0;
    return NOT_SUPPORTED;
}
u32 WIN(NetUserGetGroups, 28)
NetUserGetGroups(Name server, Name user, u32 level, void **out, u32 size, u32 *read, u32 *total) {
    (void)server, (void)user, (void)level, (void)size;
    return no_list(out, read, total);
}
u32 WIN(NetUserGetLocalGroups, 32)
NetUserGetLocalGroups(Name server, Name user, u32 level, u32 flags, void **out, u32 size, u32 *read, u32 *total) {
    (void)server, (void)user, (void)level, (void)flags, (void)size;
    return no_list(out, read, total);
}
u32 WIN(NetGroupAddUser, 12) NetGroupAddUser(Name server, Name group, Name user) {
    (void)server, (void)group, (void)user;
    return NOT_SUPPORTED;
}
u32 WIN(NetGroupDelUser, 12) NetGroupDelUser(Name server, Name group, Name user) {
    (void)server, (void)group, (void)user;
    return NOT_SUPPORTED;
}
u32 WIN(NetLocalGroupAdd, 16) NetLocalGroupAdd(Name server, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)level, (void)info, (void)wrong;
    return NOT_SUPPORTED;
}
u32 WIN(NetLocalGroupDel, 8) NetLocalGroupDel(Name server, Name group) {
    (void)server, (void)group;
    return NO_GROUP;
}
u32 WIN(NetLocalGroupGetInfo, 16) NetLocalGroupGetInfo(Name server, Name group, u32 level, void **out) {
    (void)server, (void)group, (void)level;
    if (out) *out = NULL;
    return NO_GROUP;
}
u32 WIN(NetLocalGroupSetInfo, 20)
NetLocalGroupSetInfo(Name server, Name group, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)group, (void)level, (void)info, (void)wrong;
    return NO_GROUP;
}
u32 WIN(NetLocalGroupAddMembers, 20)
NetLocalGroupAddMembers(Name server, Name group, u32 level, const void *members, u32 count) {
    (void)server, (void)group, (void)level, (void)members, (void)count;
    return NO_GROUP;
}
u32 WIN(NetLocalGroupDelMembers, 20)
NetLocalGroupDelMembers(Name server, Name group, u32 level, const void *members, u32 count) {
    (void)server, (void)group, (void)level, (void)members, (void)count;
    return NO_GROUP;
}
u32 WIN(NetShareAdd, 16) NetShareAdd(Name server, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)level, (void)info, (void)wrong;
    return NOT_SUPPORTED;
}
u32 WIN(NetShareDel, 12) NetShareDel(Name server, Name share, u32 reserved) {
    (void)server, (void)share, (void)reserved;
    return NO_SHARE;
}
u32 WIN(NetShareGetInfo, 16) NetShareGetInfo(Name server, Name share, u32 level, void **out) {
    (void)server, (void)share, (void)level;
    if (out) *out = NULL;
    return NO_SHARE;
}
u32 WIN(NetShareSetInfo, 20) NetShareSetInfo(Name server, Name share, u32 level, const void *info, u32 *wrong) {
    (void)server, (void)share, (void)level, (void)info, (void)wrong;
    return NO_SHARE;
}
u32 WIN(DsGetDcNameW, 24)
DsGetDcNameW(Name computer, Name domain, const void *guid, Name site, u32 flags, void **out) {
    (void)computer, (void)domain, (void)guid, (void)site, (void)flags;
    if (!out) return 87;
    *out = NULL;
    return NO_DOMAIN;
}

int WIN(LsaAddAccountRights, 16)
LsaAddAccountRights(uintptr_t policy, const void *sid, const void *rights, u32 count) {
    (void)policy, (void)sid, (void)rights, (void)count;
    return NT_NOT_SUPPORTED;
}
int WIN(LsaRemoveAccountRights, 20)
LsaRemoveAccountRights(uintptr_t policy, const void *sid, uint8_t all, const void *rights, u32 count) {
    (void)policy, (void)sid, (void)all, (void)rights, (void)count;
    return NT_NOT_SUPPORTED;
}
int WIN(LsaEnumerateAccountsWithUserRight, 16)
LsaEnumerateAccountsWithUserRight(uintptr_t policy, const void *right, void **out, u32 *count) {
    (void)policy, (void)right;
    if (out) *out = NULL;
    if (count) *count = 0;
    return NT_NO_MORE_ENTRIES;
}

// No provider for WinNT:, LDAP: or another name space is installed.
int WIN(ADsGetObject, 12) ADsGetObject(Name path, const void *iid, void **out) {
    if (!path || !iid || !out) return INVALID_POINTER;
    *out = NULL;
    return ADS_BAD_PATH;
}
int WIN(ADsOpenObject, 24)
ADsOpenObject(Name path, Name user, Name password, u32 flags, const void *iid, void **out) {
    (void)user, (void)password, (void)flags;
    return ADsGetObject(path, iid, out);
}
