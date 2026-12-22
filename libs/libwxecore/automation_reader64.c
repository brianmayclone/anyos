// SPDX-License-Identifier: MIT
// PE64 COM runs in wxegdi. It only needs resource, file and pipe imports,
// not the MSI database, client registry or installer entry points.
#include <stddef.h>
#include <stdint.h>

#define IMPORT __declspec(dllimport)
typedef unsigned char Byte;
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT unsigned WxePipe(unsigned *, unsigned);
IMPORT unsigned WxeMsiStart(unsigned, unsigned);

#include "msi_io.h"

IMPORT unsigned GetModuleFileNameW(uintptr_t, uint16_t *, unsigned);
IMPORT uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned,
                             uintptr_t);
IMPORT int GetFileSizeEx(uintptr_t, uint64_t *);
extern void *malloc(size_t);
extern void free(void *);

// Some local servers ship a separate type library. Only consider the
// executing server's own sibling, never a path supplied by the RPC client.
static Byte *server_library(unsigned *len) {
    uint16_t path[260];
    unsigned n = GetModuleFileNameW(0, path, 260);
    if (n < 8 || n >= 260 || path[1] != ':' || path[2] != '\\' ||
        path[n-4] != '.' || (path[n-3] | 32) != 'e' ||
        (path[n-2] | 32) != 'x' || (path[n-1] | 32) != 'e') return NULL;
    path[n-3] = 't';
    path[n-2] = 'l';
    path[n-1] = 'b';
    path[n] = 0;
    uintptr_t f = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX) return NULL;
    uint64_t size = 0;
    Byte *bytes = NULL;
    if (GetFileSizeEx(f, &size) && size >= 32 && size <= 1024 * 1024) {
        bytes = malloc((size_t)size);
        if (bytes && (f > UINT32_MAX || !read_bytes((unsigned)f, bytes, (unsigned)size))) {
            free(bytes);
            bytes = NULL;
        }
    }
    CloseHandle(f);
    if (bytes) *len = (unsigned)size;
    return bytes;
}

#include "automation_reader.h"
