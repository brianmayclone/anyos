// SPDX-License-Identifier: MIT
// Shared PE32+ known-folder and CSIDL paths, including verification and
// directory creation. Use ole32's allocator for the caller-owned result.
#include <stdint.h>
#include <stddef.h>

typedef uint16_t Unit;
__declspec(dllimport) void *CoTaskMemAlloc(size_t);
static void *folder_alloc(uintptr_t heap, unsigned flags, size_t bytes) {
    (void)heap;
    (void)flags;
    return CoTaskMemAlloc(bytes);
}

// Regular imports bind through the kernel32 import library. The only heap
// allocation in shell_folders.h is the SHGetKnownFolderPath result.
#define IMPORT
#define EXPORT __declspec(dllexport)
#define HeapAlloc folder_alloc
#include "../shell_folders.h"

__declspec(dllimport) Unit **WxeCommandLineToArgvW(const Unit *, int *);
EXPORT Unit **CommandLineToArgvW(const Unit *line, int *count) {
    if (!line || !count) {
        extern void SetLastError(unsigned);
        SetLastError(87);
        return NULL;
    }
    return WxeCommandLineToArgvW(line, count);
}
