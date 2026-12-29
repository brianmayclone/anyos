// SPDX-License-Identifier: MIT
// Part of services.exe: carries out what programs left for the start of the
// system with MoveFileExW (delayed_move.c). This runs before any Windows
// program can start, with the account of approved installations and not as
// root, so an entry can do no more than the installation that wrote it.
#include "pending_moves.h"
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegDeleteValueW(H, const W *);
API long RegCloseKey(H);
API U GetFileAttributesW(const W *);
API int SetFileAttributesW(const W *, U);
API int DeleteFileW(const W *);
API int RemoveDirectoryW(const W *);
API int WxeMoveFile(const W *, const W *, U);
// INSTALLED: the kernel moves the file only if nobody but an installation or
// root can have written it, and checks that together with the move. What
// somebody else put in its place must not get to where an installation wanted
// its own file.
enum { READ_ONLY = 1, DIRECTORY = 0x10, LINK = 0x400, INSTALLED = 0x100 };

// Whether a folder above the file is a link. The folder of a user can have
// got one since the entry was written. One that comes later stops the change
// itself: the kernel follows no link on the way to what it deletes or moves.
static int through_link(W *path) {
    for (U i = 7; path[i]; ++i) {
        if (path[i] != '\\') continue;
        path[i] = 0;
        U attributes = GetFileAttributesW(path);
        path[i] = '\\';
        if (attributes == ~0u || attributes & LINK) return 1;
    }
    return 0;
}

static void carry_out(W *from, W *to) {
    U replace = to[0] == '!';
    to += replace;
    if (!pending_name(from) || (to[0] && !pending_name(to))) return;
    from[1] = '\\'; // `\\?\`, for the functions of kernel32
    if (through_link(from)) return;
    U attributes = GetFileAttributesW(from);
    if (attributes == ~0u) return;
    if (to[0]) {
        to[1] = '\\';
        if (!through_link(to)) WxeMoveFile(from, to, replace | INSTALLED);
        return;
    }
    if (attributes & DIRECTORY) {
        RemoveDirectoryW(from);
        return;
    }
    if (attributes & READ_ONLY && !(attributes & LINK)) SetFileAttributesW(from, attributes & ~(U)READ_ONLY);
    DeleteFileW(from);
}

void pending_moves(void) {
    static W list[PENDING_LIMIT / 2];
    H key;
    if (RegOpenKeyExW(0x80000002u, PENDING_KEY, 0, 3, &key)) return;
    U type = 0, bytes = sizeof list;
    long error = RegQueryValueExW(key, PENDING_VALUE, 0, &type, list, &bytes);
    if (!error && type == 7) {
        // A failed entry is not tried again, as on Windows.
        for (uint32_t at = 0, to = 0, next; (next = pending_next(list, bytes / 2, at, &to)) != 0; at = next)
            carry_out(list + at, list + to);
    }
    // After a power failure before this point the next start begins again.
    // What is done already is no longer there then.
    if (error != 2) RegDeleteValueW(key, PENDING_VALUE);
    RegCloseKey(key);
}
