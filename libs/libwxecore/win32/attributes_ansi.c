// SPDX-License-Identifier: MIT
// GetFileAttributesExA for both kinds of programs.
#include "dispatcher.h"
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall GetFileAttributesExW(const u16 *, u32, void *);

int WIN(GetFileAttributesExA, 12) GetFileAttributesExA(const char *path, u32 level, void *data) {
    enum { MOST = 260 }; // the longest path of an ANSI function
    u16 wide[MOST];
    if (!path || !MultiByteToWideChar(0, 0, path, -1, wide, MOST)) {
        SetLastError(path ? 206 : 3); // ERROR_FILENAME_EXCED_RANGE, ERROR_PATH_NOT_FOUND
        return 0;
    }
    return GetFileAttributesExW(wide, level, data);
}
