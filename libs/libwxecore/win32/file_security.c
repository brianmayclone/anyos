// SPDX-License-Identifier: MIT
// anyOS keeps an owner, a group and four permission bits for each of owner,
// group and others with every file. The access list says exactly that, in the
// way of Samba: users are S-1-22-1-n, groups S-1-22-2-n.
#include "dispatcher.h"
#include "administrator.h"
#include "file_security.h"

DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT void __stdcall SetLastError(u32);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
u32 wxe_rpc_thread_identity(u32 *);
int wxe_thread_only_names(void);
#ifdef _M_IX86
static int current_principal(u32 *identity) { return (int)wxe_call(0x2aa, U(identity), 0, 0, 0); }
static u32 file_mode(const u16 *path, u32 *identity, u32 *mode) { return wxe_call(0x310, U(path), U(identity), U(mode), 0); }
#else
DISPATCH_IMPORT int WxeCurrentPrincipal(u32 *);
DISPATCH_IMPORT u32 WxeNamedPrincipal(const u16 *, u32 *, u32 *);
#define current_principal WxeCurrentPrincipal
#define file_mode WxeNamedPrincipal
#endif

enum {
    OWNER = 1, GROUP = 2, DACL = 4, LABEL = 0x10, SPLIT = 0xf0000000u,
    MAY_READ = 1, MAY_MODIFY = 2, MAY_DELETE = 4, MAY_CREATE = 8, MAY_ALL = 15,
    ALLOW = 0, DENY = 1
};
static int failed(u32 code) {
    SetLastError(code);
    return 0;
}
static void put_sid(u32 *at, u32 kind, u32 number) {
    at[0] = 0x201; // revision 1, two parts
    at[1] = 22u << 24;
    at[2] = kind;
    at[3] = number;
}
static u32 rights(u32 bits) {
    if (bits == MAY_ALL) return 0x1f01ff; // FILE_ALL_ACCESS
    return (bits & MAY_READ ? 0x1200a9 : 0) | (bits & MAY_MODIFY ? 0x120116 : 0) | (bits & MAY_DELETE ? 0x10040 : 0) |
           (bits & MAY_CREATE ? 0x6 : 0);
}
static u32 *entry(u32 *acl, u32 type, u32 mask, u32 kind, u32 number) { // type: also the inheritance flags
    if (!mask) return acl;
    u32 *ace = acl + (acl[0] >> 16) / 4, bytes = kind ? 24 : 20;
    ace[0] = type | bytes << 16;
    ace[1] = mask;
    if (kind) put_sid(ace + 2, kind, number);
    else ace[2] = 0x101, ace[3] = 1u << 24, ace[4] = 0; // Everyone
    acl[0] += bytes << 16;
    ++acl[1];
    return acl;
}

u32 wxe_file_descriptor(const u16 *path, u32 info, u32 *out, u32 *status) {
    u32 caller, process, identity, mode;
    *status = 0;
    if (info & 8) *status = 1314; // auditing needs a privilege nobody holds
    else if (info & ~(OWNER | GROUP | DACL | LABEL | SPLIT)) *status = 87;
    else if (!current_principal(&process) || (wxe_rpc_thread_identity(&caller) && caller != process && !wxe_thread_only_names())) *status = 5;
    else *status = file_mode(path, &identity, &mode);
    if (*status) return 0;
    u32 uid = identity & 65535, gid = identity >> 16, *next = out + 5;
    out[0] = 0x80000001; // revision 1, self-relative
    out[1] = out[2] = out[3] = out[4] = 0;
    if (info & OWNER) {
        out[1] = (u32)(next - out) * 4;
        put_sid(next, 1, uid);
        next += 4;
    }
    if (info & GROUP) {
        out[2] = (u32)(next - out) * 4;
        put_sid(next, 2, gid);
        next += 4;
    }
    if (info & DACL) {
        u32 owner = uid ? mode >> 8 & 15 : MAY_ALL, group = mode >> 4 & 15, others = mode & 15;
        out[0] |= 4u << 16; // SE_DACL_PRESENT
        out[4] = (u32)(next - out) * 4;
        next[0] = 2 | 8u << 16;
        next[1] = 0;
        // Files and directories in a directory take over these modes.
        int passed_on = mode == 0xfff || (administrator(uid) && (mode == 0xf00 || mode == 0xf11));
        u32 flags = passed_on && (GetFileAttributesW(path) & 0x80000010u) == 16 ? 3u << 8 : 0;
        // The first class that fits decides in anyOS, a Windows list adds up.
        entry(next, DENY | flags, rights((group | others) & ~owner) & ~rights(owner), 1, uid);
        entry(next, DENY | flags, rights(others & ~group) & ~rights(group), 2, gid);
        entry(next, ALLOW | flags, rights(owner), 1, uid);
        if (uid) entry(next, ALLOW | flags, rights(MAY_ALL), 1, 0); // root passes every check
        entry(next, ALLOW | flags, rights(group), 2, gid);
        entry(next, ALLOW | flags, rights(others), 0, 0);
        next += (next[0] >> 16) / 4;
    }
    return (u32)(next - out) * 4;
}

int WIN(GetFileSecurityW, 20) GetFileSecurityW(const u16 *path, u32 info, void *out, u32 capacity, u32 *needed) {
    u32 sd[FILE_DESCRIPTOR_MAX / 4], status;
    if (!path || !needed || !info) return failed(87);
    *needed = 0;
    u32 bytes = wxe_file_descriptor(path, info, sd, &status);
    if (!bytes) return failed(status);
    *needed = bytes;
    if (capacity < bytes) return failed(122);
    if (!out) return failed(87);
    __builtin_memcpy(out, sd, bytes);
    return 1;
}
// Changing a list is not supported. Say so, the caller must not believe that
// its rule is in force.
int WIN(SetFileSecurityW, 12) SetFileSecurityW(const u16 *path, u32 info, const void *descriptor) {
    (void)info;
    return failed(path && descriptor ? 50 : 87);
}
int WIN(SetFileSecurityA, 12) SetFileSecurityA(const char *path, u32 info, const void *descriptor) {
    (void)info;
    return failed(path && descriptor ? 50 : 87);
}
int WIN(GetFileSecurityA, 20) GetFileSecurityA(const char *name, u32 info, void *out, u32 capacity, u32 *needed) {
    u16 path[1024];
    if (!name) return failed(87);
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return GetFileSecurityW(path, info, out, capacity, needed);
}
