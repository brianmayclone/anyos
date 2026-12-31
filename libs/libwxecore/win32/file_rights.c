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
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall FindClose(uintptr_t);
int __stdcall IsValidAcl(const void *);
#ifdef _M_IX86
static u32 file_mode(const u16 *path, u32 *identity, u32 *mode) { return wxe_call(0x310, U(path), U(identity), U(mode), 0); }
static u32 change_mode(const u16 *path, u32 mode) { return wxe_call(0x2d8, U(path), mode, 1, 0); }
static u32 may_change(const u16 *path, u32 mode) { return wxe_call(0x2d8, U(path), mode, 2, 0); }
#else
DISPATCH_IMPORT u32 WxeNamedPrincipal(const u16 *, u32 *, u32 *);
DISPATCH_IMPORT u32 WxeFileRights(const u16 *, u32, u32);
#define file_mode WxeNamedPrincipal
static u32 change_mode(const u16 *path, u32 mode) { return WxeFileRights(path, mode, 1); }
static u32 may_change(const u16 *path, u32 mode) { return WxeFileRights(path, mode, 2); }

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
    u32 all = right_of(EVERYONE);
    if (right_of(USERS) > all) all = right_of(USERS);
    // Root passes every check, a list that says otherwise is not in force. It
    // need not be named where all users have every right, it is one of them.
    if (all != FULL && right_of(ROOT) != FULL && (right_of(ADMINS) != FULL || right_of(SYSTEM) != FULL)) return 50;
    if (right_of(GROUP) > all) return 50;
    *mode = all == FULL ? 0xfff : all == READ ? 0xf11 : 0xf00;
#undef right_of
    return 0;
}

// The list that setup programs made with NSIS give their folder for plug-ins:
// everything for administrators, listing and reading for the others. No mode
// says exactly this. Here nobody but the owner may change anything in the
// folder, while the list lets others delete. There are two such lists.
static int plugin_folder(const u32 *list) {
    enum { OTHERS = 9, NSIS_309 = 0x001200c1, NSIS_251 = 0x00130041 };
    static const u32 LIST[13] = {0x00340002, 2, 0x00180300, 0x10000000, 0x201, 5u << 24, 32, 544,
                                 0x00140300, NSIS_309, 0x101, 1u << 24, 0};
    for (u32 i = 0; i < 13; ++i) // The first number has the length.
        if (list[i] != LIST[i] && (i != OTHERS || list[i] != NSIS_251)) return 0;
    return 1;
}
u32 wxe_new_folder_mode(const void *list, u32 *mode) {
    if (list && IsValidAcl(list) && plugin_folder(list)) {
        *mode = 0xf11;
        return 0;
    }
    return wxe_list_mode(list, 1, UINT32_MAX, mode);
}

// As in Windows, what is in a folder and had its rights gets the new ones too.
// Anything with an owner or rights of its own keeps them. Each folder comes
// after its content, so nobody can add to it before. A folder that must not
// change keeps its content as well.
static void pass_on(u16 *path, u32 length, u32 owner, u32 old, u32 mode, u32 depth) {
    enum { PATH = 1024, DEPTH = 32, FOLDER = 0x10, LINK = 0x400 };
    struct { u32 attributes, more[10]; u16 name[260], short_name[14]; } found;
    _Static_assert(sizeof found == 592, "WIN32_FIND_DATAW");
    if (depth == DEPTH || length + 3 > PATH) return;
    path[length] = '\\', path[length + 1] = '*', path[length + 2] = 0;
    uintptr_t search = FindFirstFileW(path, &found);
    if (search == UINTPTR_MAX) return;
    do {
        const u16 *name = found.name;
        u32 n = 0, identity, own;
        while (n < 260 && name[n]) ++n;
        if ((name[0] == '.' && (n == 1 || (n == 2 && name[1] == '.'))) || (found.attributes & LINK) || length + n + 2 > PATH) continue;
        __builtin_memcpy(path + length + 1, name, n * 2);
        path[length + 1 + n] = 0;
        if (file_mode(path, &identity, &own) || (identity & 65535) != owner || own != old || !may_change(path, mode)) continue;
        if (found.attributes & FOLDER) {
            pass_on(path, length + 1 + n, owner, old, mode, depth + 1);
            path[length + 1 + n] = 0;
        }
        change_mode(path, mode);
    } while (FindNextFileW(search, &found));
    FindClose(search);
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
    if (!may_change(path, mode)) return GetLastError();
    if ((attributes & 0x410) == 16 && mode && mode != old) {
        u16 copy[1024];
        u32 n = 0;
        while (n < 1000 && path[n]) copy[n] = path[n], ++n;
        int whole = !path[n];
        while (n && (copy[n - 1] == '\\' || copy[n - 1] == '/')) --n;
        if (whole) pass_on(copy, n, identity & 65535, old, mode, 0);
    }
    return change_mode(path, mode) ? 0 : GetLastError();
}
