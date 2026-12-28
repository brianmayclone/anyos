// SPDX-License-Identifier: MIT
// PE32+: what kind of program a file is, and folders made after another one.
#include "calls64.h"

uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
int ReadFile(uintptr_t, void *, u32, u32 *, void *);
u32 SetFilePointer(uintptr_t, int, int *, u32);
int CreateDirectoryW(const u16 *, const void *);
u32 GetFileAttributesW(const u16 *);
int SetFileAttributesW(const u16 *, u32);
int CloseHandle(uintptr_t);

static int refuse(u32 error) { return SetLastError(error), 0; }
static int read_at(uintptr_t file, u32 at, void *out, u32 size) {
    u32 got = 0;
    return SetFilePointer(file, (int)at, NULL, 0) == at && ReadFile(file, out, size, &got, NULL) && got == size;
}

// SCS_32BIT_BINARY is 0 and SCS_64BIT_BINARY 6. A library is no program.
EXPORT int GetBinaryTypeW(const u16 *path, u32 *kind) {
    enum { NOT_A_PROGRAM = 193, LIBRARY = 0x2000 };
    u32 at = 0;
    u16 mark = 0;
    struct { u32 mark; u16 machine, sections; u32 rest[3]; u16 optional, flags; } head = {0};
    _Static_assert(sizeof head == 24, "PE signature and COFF header");
    if (!path || !kind) return refuse(87);
    const uintptr_t file = CreateFileW(path, 0x80000000u, 3, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    const int whole = read_at(file, 0, &mark, 2) && mark == 0x5a4d && read_at(file, 0x3c, &at, 4) &&
                      at < 0x10000000 && read_at(file, at, &head, sizeof head) && head.mark == 0x4550;
    CloseHandle(file);
    if (!whole || head.flags & LIBRARY || (head.machine != 0x14c && head.machine != 0x8664))
        return refuse(NOT_A_PROGRAM);
    *kind = head.machine == 0x8664 ? 6 : 0;
    return 1;
}

// The new folder gets the attributes of the first one.
EXPORT int CreateDirectoryExW(const u16 *like, const u16 *path, const void *security) {
    const u32 found = like ? GetFileAttributesW(like) : 0x10;
    if (found == UINT32_MAX) return 0;
    if (!(found & 0x10)) return refuse(267); // ERROR_DIRECTORY
    if (!CreateDirectoryW(path, security)) return 0;
    const u32 kept = found & 0x2126; // hidden, system, archive, temporary, not indexed
    return !kept || SetFileAttributesW(path, kept);
}
