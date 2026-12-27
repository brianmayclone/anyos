// SPDX-License-Identifier: MIT
// SHPathPrepareForWriteW for PE32 and PE32+: a folder that is about to be
// written to exists, or comes into being if the caller wants that.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
enum { CREATE = 1, ASK = 2, IGNORE_NAME = 4, PATH = 260, FOLDER = 16 };
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
int API SHCreateDirectoryExW(uintptr_t, const u16 *, const void *);
DISPATCH_IMPORT int __stdcall MessageBoxW(uintptr_t, const u16 *, const u16 *, u32);

u32 WIN(SHPathPrepareForWriteW, 16)
SHPathPrepareForWriteW(uintptr_t owner, void *modeless, const u16 *path, u32 flags) {
    u16 folder[PATH];
    u32 n = 0;
    (void)modeless;
    if (!path || !*path || (flags & (CREATE | ASK)) == (CREATE | ASK)) return 0x80070057;
    for (; path[n]; ++n) {
        if (n + 1 >= PATH) return 0x800700ce;
        folder[n] = path[n] == '/' ? '\\' : path[n];
    }
    if (flags & IGNORE_NAME) {
        while (n && folder[n - 1] != '\\') --n;
        if (!n) return 0; // the current folder
    }
    // A root keeps its backslash.
    if (n > 1 && folder[n - 1] == '\\' && folder[n - 2] != ':') --n;
    folder[n] = 0;
    u32 attributes = GetFileAttributesW(folder);
    if (attributes != UINT32_MAX) return attributes & FOLDER ? 0 : 0x8007010b;
    if (!(flags & (CREATE | ASK))) return 0x80070003;
    if (flags & ASK) {
        if (!owner) return 0x80070003; // Nobody to ask.
        if (MessageBoxW(owner, L"This folder does not exist. Do you want to create it?", folder, 0x24) != 6)
            return 0x800704c7;
    }
    int error = SHCreateDirectoryExW(owner, folder, NULL);
    return !error || error == 183 ? 0 : 0x80070000u | (u32)error;
}
