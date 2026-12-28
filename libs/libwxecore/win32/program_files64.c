// SPDX-License-Identifier: MIT
// PE32+: folders made after another one.
#include "calls64.h"

int CreateDirectoryW(const u16 *, const void *);
u32 GetFileAttributesW(const u16 *);
int SetFileAttributesW(const u16 *, u32);

static int refuse(u32 error) { return SetLastError(error), 0; }

// The new folder gets the attributes of the first one.
EXPORT int CreateDirectoryExW(const u16 *like, const u16 *path, const void *security) {
    const u32 found = like ? GetFileAttributesW(like) : 0x10;
    if (found == UINT32_MAX) return 0;
    if (!(found & 0x10)) return refuse(267); // ERROR_DIRECTORY
    if (!CreateDirectoryW(path, security)) return 0;
    const u32 kept = found & 0x2126; // hidden, system, archive, temporary, not indexed
    return !kept || SetFileAttributesW(path, kept);
}
