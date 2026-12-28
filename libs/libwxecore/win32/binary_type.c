// SPDX-License-Identifier: MIT
// GetBinaryType for PE32 and PE32+: which subsystem runs a program file.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT u32 __stdcall SetFilePointer(uintptr_t, int, int *, u32);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

enum { WIN32_PROGRAM, DOS_PROGRAM, WIN16_PROGRAM, PIF_FILE, POSIX_PROGRAM, OS2_PROGRAM, WIN64_PROGRAM };
enum { BAD_FORMAT = 193, ROOM = 1024 };

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

static int ends_with(const u16 *name, const char *end) {
    u32 n = 0, m = 0;
    while (name[n]) ++n;
    while (end[m]) ++m;
    if (n < m) return 0;
    for (u32 i = 0; i < m; ++i) {
        u16 c = name[n - m + i];
        if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != end[i]) return 0;
    }
    return 1;
}

static int read_at(uintptr_t file, u32 offset, void *data, u32 size) {
    u32 done = 0;
    return SetFilePointer(file, (int)offset, NULL, 0) == offset && ReadFile(file, data, size, &done, NULL) && done == size;
}

static int classify(uintptr_t file, const u16 *name) {
    unsigned char dos[64], head[64];
    u32 at;
    if (!read_at(file, 0, dos, sizeof dos) || dos[0] != 'M' || dos[1] != 'Z')
        return ends_with(name, ".com") ? DOS_PROGRAM : ends_with(name, ".pif") ? PIF_FILE : -1;
    __builtin_memcpy(&at, dos + 60, 4);
    if (at > INT32_MAX || !read_at(file, at, head, sizeof head)) return DOS_PROGRAM;
    if (head[0] == 'P' && head[1] == 'E' && !head[2] && !head[3]) {
        const u32 machine = head[4] | head[5] << 8, flags = head[22] | head[23] << 8;
        if (flags & 0x2000) return -1; // a library
        return machine == 0x14c ? WIN32_PROGRAM : machine == 0x8664 ? WIN64_PROGRAM : -1;
    }
    if (head[0] == 'N' && head[1] == 'E') return head[54] == 1 ? OS2_PROGRAM : WIN16_PROGRAM;
    return DOS_PROGRAM;
}

int WIN(GetBinaryTypeW, 8) API GetBinaryTypeW(const u16 *name, u32 *type) {
    if (!name || !type) return fail(87);
    uintptr_t file = CreateFileW(name, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    const int found = classify(file, name);
    CloseHandle(file);
    if (found < 0) return fail(BAD_FORMAT);
    *type = (u32)found;
    return 1;
}
int WIN(GetBinaryTypeA, 8) API GetBinaryTypeA(const char *name, u32 *type) {
    u16 wide[ROOM];
    if (!name) return fail(87);
    return MultiByteToWideChar(0, 0, name, -1, wide, ROOM) ? GetBinaryTypeW(wide, type) : 0;
}
