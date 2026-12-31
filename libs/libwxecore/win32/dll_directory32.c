// SPDX-License-Identifier: MIT
// SetDllDirectory and AddDllDirectory of PE32 programs. Their directories are
// searched after the one of the program and before the system. PE32+ keeps it in loader_lock.h.
#include "dll_directory32.h"
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
void __stdcall AcquireSRWLockExclusive(void *);
void __stdcall ReleaseSRWLockExclusive(void *);
u32 __stdcall GetFileAttributesW(const u16 *);

enum { UNITS = 512 };
static void *lock;
static u16 directory[UNITS];
static u32 length;
// The cookie of AddDllDirectory is the place in this table.
static struct {
    u32 length;
    u16 path[UNITS];
} added[ADDED_DIRECTORIES];

int WIN(SetDllDirectoryW, 4) SetDllDirectoryW(const u16 *name) {
    u16 path[UNITS];
    u32 n = 0;
    if (name && *name) {
        n = GetFullPathNameW(name, UNITS, path, NULL);
        if (!n || n >= UNITS) {
            SetLastError(n ? 206 : 87);
            return 0;
        }
    }
    AcquireSRWLockExclusive(&lock);
    for (u32 i = 0; i < n; ++i) directory[i] = path[i];
    length = n;
    ReleaseSRWLockExclusive(&lock);
    return 1;
}
int WIN(SetDllDirectoryA, 4) SetDllDirectoryA(const char *name) {
    u16 path[UNITS];
    if (!name || !*name) return SetDllDirectoryW(NULL);
    return MultiByteToWideChar(0, 0, name, -1, path, UNITS) ? SetDllDirectoryW(path) : 0;
}
u32 WIN(GetDllDirectoryW, 8) GetDllDirectoryW(u32 cap, u16 *out) {
    AcquireSRWLockExclusive(&lock);
    u32 n = length;
    if (out && cap > n) {
        for (u32 i = 0; i < n; ++i) out[i] = directory[i];
        out[n] = 0;
    } else {
        ++n; // the space it needs
    }
    ReleaseSRWLockExclusive(&lock);
    SetLastError(0);
    return n;
}
static int refuse(u32 code) {
    SetLastError(code);
    return 0;
}
WIN(AddDllDirectory, 4) void *AddDllDirectory(const u16 *name) {
    u32 n = 0, at = 0;
    while (name && n < UNITS && name[n]) ++n;
    // Only an absolute path is accepted.
    if (n < 3 || n == UNITS || !((name[1] == ':' && name[2] == '\\') || (name[0] == '\\' && name[1] == '\\')))
        return refuse(87), NULL;
    u32 attributes = GetFileAttributesW(name);
    if (attributes == UINT32_MAX || !(attributes & 16)) return refuse(2), NULL;
    AcquireSRWLockExclusive(&lock);
    while (at < ADDED_DIRECTORIES && added[at].length) ++at;
    if (at < ADDED_DIRECTORIES) {
        for (u32 i = 0; i < n; ++i) added[at].path[i] = name[i];
        added[at].length = n;
    }
    ReleaseSRWLockExclusive(&lock);
    return at < ADDED_DIRECTORIES ? &added[at] : (refuse(8), NULL);
}
int WIN(RemoveDllDirectory, 4) RemoveDllDirectory(void *entry) {
    int found = 0;
    AcquireSRWLockExclusive(&lock);
    for (u32 i = 0; i < ADDED_DIRECTORIES; ++i)
        if (entry == &added[i] && added[i].length) {
            added[i].length = 0;
            found = 1;
        }
    ReleaseSRWLockExclusive(&lock);
    return found ? 1 : refuse(87);
}
u32 wxe_dll_directory(u32 which, u16 *out, u32 cap) {
    AcquireSRWLockExclusive(&lock);
    const u16 *from = which ? added[which - 1].path : directory;
    u32 n = which ? added[which - 1].length : length;
    if (n + 1 >= cap) n = 0;
    for (u32 i = 0; i < n; ++i) out[i] = from[i];
    ReleaseSRWLockExclusive(&lock);
    if (n && out[n - 1] != '\\') out[n++] = '\\';
    return n;
}
