// SPDX-License-Identifier: MIT
// Both PE formats use the same WIN32_FIND_DATAW layout. The WXE kernel
// keeps the search cursor and allocates an ABI-sized handle.
#include "runtime.h"

u32 WIN(FindFirstFileW, 8) FindFirstFileW(const u16 *name, void *data) {
    return wxe_call(0x262, U(name), U(data), 0, 0);
}

int WIN(FindNextFileW, 8) FindNextFileW(u32 handle, void *data) {
    return wxe_call(0x295, handle, U(data), 0, 0);
}

int WIN(FindClose, 4) FindClose(u32 handle) {
    return wxe_call(0x263, handle, 0, 0, 0);
}

int WIN(GetFileAttributesExW, 12) GetFileAttributesExW(const u16 *name, u32 level, void *data) {
    return wxe_call(0x292, U(name), level, U(data), 0);
}
