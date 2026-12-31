// SPDX-License-Identifier: MIT
// Changes the access list of a file or directory. Children take over the mode
// of their directory for three modes only: private to root, readable by all
// and open to all. A list is accepted when it says exactly one of these. Every
// account of anyOS belongs to the Users group, so Users means everybody.
#include "dispatcher.h"
#include "file_rights.h"
#include "administrator.h"

DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
int __stdcall IsValidAcl(const void *);
#ifdef _M_IX86
static u32 file_mode(const u16 *path, u32 *identity, u32 *mode) { return wxe_call(0x310, U(path), U(identity), U(mode), 0); }
static u32 change_mode(const u16 *path, u32 mode) { return wxe_call(0x2d8, U(path), mode, 1, 0); }
#else
DISPATCH_IMPORT u32 WxeNamedPrincipal(const u16 *, u32 *, u32 *);
DISPATCH_IMPORT u32 WxeFileRights(const u16 *, u32, u32);
#define file_mode WxeNamedPrincipal
static u32 change_mode(const u16 *path, u32 mode) { return WxeFileRights(path, mode, 1); }

DISPATCH_IMPORT int WxeMakeDirectory(const u16 *);
typedef struct {
    u32 length;
    const void *descriptor;
    int inherit;
} DirectoryAttributes;

int WIN(WxeCreateDirectory, 8) WxeCreateDirectory(const u16 *path, const DirectoryAttributes *attrs) {
    // Windows does not look at the length here. The .NET runtimes leave it 0.
    if (!attrs || !attrs->descriptor) return WxeMakeDirectory(path);
    u32 mode;
    u32 status = wxe_directory_mode(attrs->descriptor, &mode);
    if (status) {
        SetLastError(status);
        return 0;
    }
    return WxeFileRights(path, mode, 0);
}
#endif

enum { NOBODY, ADMINS, SYSTEM, ROOT, USERS, EVERYONE, CREATOR, GROUP };
enum { NONE, READ, FULL };

static int who(const u32 *sid, u32 group) {
    if (sid[0] == 0x101 && sid[1] == 5u << 24 && sid[2] == 18) return SYSTEM;
    if (sid[0] == 0x101 && sid[1] == 1u << 24 && !sid[2]) return EVERYONE;
    if (sid[0] == 0x101 && sid[1] == 3u << 24 && !sid[2]) return CREATOR;
    if (sid[0] != 0x201) return NOBODY;
    if (sid[1] == 5u << 24 && sid[2] == 32) return sid[3] == 544 ? ADMINS : sid[3] == 545 ? USERS : NOBODY;
    // Setup programs name their own account beside the administrators, for
    // example Inno Setup for its temporary folder.
    if (sid[1] == 22u << 24 && sid[2] == 1 && administrator(sid[3])) return ROOT;
    if (sid[1] == 22u << 24 && sid[2] == 2 && sid[3] == group) return GROUP;
    return NOBODY;
}
int wxe_root_owner(const void *sid) {
    int found = who(sid, UINT32_MAX);
    return found == ADMINS || found == SYSTEM || found == ROOT;
}

u32 wxe_list_mode(const void *list, int directory, u32 group, u32 *mode) {
    enum { SELF, CHILDREN };
    if (!list) return 50;
    if (!IsValidAcl(list)) return 1336;
    u32 rights[GROUP + 1][2];
    for (u32 i = 0; i <= GROUP; ++i) rights[i][SELF] = rights[i][CHILDREN] = NONE;
    const u32 *ace = (const u32 *)list + 2;
    for (u32 left = ((const u16 *)list)[2]; left; --left, ace += (ace[0] >> 16) / 4) {
        u32 length = ace[0] >> 16, flags = ace[0] >> 8 & 255, right;
        if ((ace[0] & 255) || (length != 20 && length != 24)) return 50; // only grants
        if (length != ((ace[2] & 0xff00) == 0x200 ? 24u : 20u)) return 50;
        int one = who(ace + 2, group);
        // The generic and the file specific form of the same rights
        if (ace[1] == 0x10000000 || ace[1] == 0x001f01ff) right = FULL;
        else if (ace[1] == 0xa0000000 || ace[1] == 0x001200a9) right = READ;
        // Modify: whoever may change everything never changes the list itself
        else if (ace[1] == 0x001301bf && (one == USERS || one == EVERYONE)) right = FULL;
        else return 50;
        if (one == NOBODY || (flags && flags != 3 && flags != 11)) return 50;
        // Root owns what is created in a closed folder, and an owner has all
        // rights in an open one. The entry only concerns new children.
        if (one == CREATOR) {
            if (flags != 11) return 50;
            continue;
        }
        if (flags != 11 && rights[one][SELF] < right) rights[one][SELF] = right;
        if (flags && rights[one][CHILDREN] < right) rights[one][CHILDREN] = right;
    }
    // A list for administrators alone needs no heirs: nobody else gets through
    // the folder to what is created in it.
    int closed = 1;
    for (u32 i = 0; i <= GROUP; ++i)
        if (i != ADMINS && i != SYSTEM && i != ROOT && (rights[i][SELF] != NONE || rights[i][CHILDREN] != NONE)) closed = 0;
    for (u32 i = 0; i <= GROUP; ++i) {
        if (!directory) rights[i][CHILDREN] = rights[i][SELF];
        if (rights[i][SELF] != rights[i][CHILDREN] && !(closed && rights[i][CHILDREN] == NONE)) return 50;
    }
#define right_of(one) rights[one][SELF]
    // Root passes every check, a list that says otherwise is not in force.
    if (right_of(ROOT) != FULL && (right_of(ADMINS) != FULL || right_of(SYSTEM) != FULL)) return 50;
    u32 all = right_of(EVERYONE);
    if (right_of(USERS) > all) all = right_of(USERS);
    if (right_of(GROUP) > all) return 50;
    *mode = all == FULL ? 0xfff : all == READ ? 0xf11 : 0xf00;
#undef right_of
    return 0;
}

u32 wxe_set_file_list(const u16 *path, u32 info, const void *owner, const void *group, const void *list) {
    enum { OWNER = 1, GROUP_INFO = 2, DACL = 4, UNPROTECTED = 0x20000000, PROTECTED = 0x80000000 };
    if (!(info & DACL) || (info & ~(OWNER | GROUP_INFO | DACL | UNPROTECTED | PROTECTED))) return 50;
    if (((info & OWNER) && !owner) || ((info & GROUP_INFO) && !group)) return 87;
    if ((info & OWNER) && !wxe_root_owner(owner)) return 50;
    u32 attributes = GetFileAttributesW(path), identity, old, mode = 0, status;
    if (attributes == UINT32_MAX) return GetLastError();
    if ((status = file_mode(path, &identity, &old))) return status;
    // The group stays, it may only be named again.
    if ((info & GROUP_INFO) && who(group, identity >> 16) != GROUP) return 50;
    // An empty list that is open to inheritance takes the parent's rights.
    int inherit = (info & UNPROTECTED) && list && IsValidAcl(list) && !((const u16 *)list)[2];
    if (!inherit && (status = wxe_list_mode(list, !!(attributes & 16), identity >> 16, &mode))) return status;
    return change_mode(path, mode) ? 0 : GetLastError();
}
