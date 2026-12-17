// SPDX-License-Identifier: MIT
// Both PE formats use the same WIN32_FIND_DATAW layout. The WXE kernel
// keeps the search cursor and allocates an ABI-sized handle.
#include "dispatcher.h"

#ifdef _M_IX86
u32 WIN(FindFirstFileW, 8) FindFirstFileW(const u16 *name, void *data) {
    return wxe_call(0x262, U(name), U(data), 0, 0);
}

int WIN(FindNextFileW, 8) FindNextFileW(u32 handle, void *data) {
    return wxe_call(0x295, handle, U(data), 0, 0);
}

int WIN(FindClose, 4) FindClose(u32 handle) { return wxe_call(0x263, handle, 0, 0, 0); }

int WIN(GetFileAttributesExW, 12) GetFileAttributesExW(const u16 *name, u32 level, void *data) {
    return wxe_call(0x292, U(name), level, U(data), 0);
}
#else
DISPATCH_IMPORT uintptr_t FindFirstFileW(const u16 *, void *);
#endif

uintptr_t WIN(FindFirstFileExW, 24)
    FindFirstFileExW(const u16 *name, u32 level, void *data, u32 operation, const void *filter, u32 flags) {
    if (!name || !data || level > 1 || operation > 2 || filter || (flags & ~7u)) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    if (operation == 2 || (flags & 1)) {
        // The WXE directory cursor supports neither device enumeration
        // nor case-sensitive wildcard matching.
        SetLastError(50);
        return UINTPTR_MAX;
    }
    // Both standard and basic records have an empty alternate filename.
    // The cursor already batches real VFS entries. Directory-only is an
    // advisory hint on file systems without a separate directory filter.
    return FindFirstFileW(name, data);
}
