// SPDX-License-Identifier: MIT
// GetFileAttributesExA and WaitNamedPipeA for both kinds of programs.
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

int __stdcall WaitNamedPipeW(const u16 *, u32);
int WIN(WaitNamedPipeA, 8) WaitNamedPipeA(const char *name, u32 ms) {
    enum { MOST = 260 }; // a pipe has at most 256 characters
    u16 wide[MOST];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, wide, MOST)) {
        SetLastError(name ? 123 : 87); // ERROR_INVALID_NAME, ERROR_INVALID_PARAMETER
        return 0;
    }
    return WaitNamedPipeW(wide, ms);
}
