// SPDX-License-Identifier: MIT
// Read-only PE32 FDI probe. The host checks the input SHA-256 values before
// boot. CRC32 here compares decompressed contents, never publisher trust.
#include <stdint.h>
typedef uint32_t u32;
#include "windows_fdi.h"
#define API __declspec(dllimport) __stdcall
API u32 GetProcessHeap(void);
API void *HeapAlloc(u32, u32, u32);
API int HeapFree(u32, u32, void *);
API u32 CreateFileW(const uint16_t *, u32, u32, void *, u32, u32, u32);
API int ReadFile(u32, void *, u32, u32 *, void *);
API int CloseHandle(u32);
API u32 SetFilePointer(u32, int, int *, u32);

static u32 lookup[256], crc, bytes, members, remaining, allocations;
static void *allocate(u32 size) {
    void *p = HeapAlloc(GetProcessHeap(), 0, size);
    if (p) ++allocations;
    return p;
}
static void release(void *p) {
    if (HeapFree(GetProcessHeap(), 0, p)) --allocations;
}
static intptr_t open_cab(const char *file, int mode, int perm) {
    (void)mode;
    (void)perm;
    uint16_t path[260];
    unsigned i = 0;
    for (; file[i] && i < 259; ++i)
        path[i] = (unsigned char)file[i];
    if (file[i]) return -1;
    path[i] = 0;
    return CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
}
static u32 read_cab(intptr_t fd, void *data, u32 size) {
    u32 got;
    return ReadFile(fd, data, size, &got, 0) ? got : ~0u;
}
static int close_cab(intptr_t fd) { return CloseHandle(fd) ? 0 : -1; }
static int seek_cab(intptr_t fd, int offset, int mode) { return SetFilePointer(fd, offset, 0, mode); }
static u32 consume(intptr_t fd, const void *data, u32 size) {
    if (fd != 1 || size > remaining) return ~0u;
    remaining -= size;
    bytes += size;
    for (u32 i = 0; i < size; ++i)
        crc = lookup[(crc ^ ((const unsigned char *)data)[i]) & 255] ^ (crc >> 8);
    return size;
}
static intptr_t notice(int type, CabNotice *n) {
    if (type == 0) return 0;
    if (type == 2 && n->size >= 0 && !remaining) {
        remaining = n->size;
        ++members;
        return 1;
    }
    return type == 3 && !remaining && n->file == 1 ? 1 : -1;
}
int mainCRTStartup(void) {
    static const struct { const char *path; u32 members, bytes, crc; } expected[] = {
        {"v32.cab", 2, 26161, 0xcd63a738},
        {"v64.cab", 2, 26161, 0xcd63a738},
        {"16.0.17928.20148\\i320.cab", 118, 80685052, 0xa40e8776},
        {"16.0.17928.20148\\i640.cab", 122, 106314113, 0x5ab3a1a8},
    };
    for (u32 i = 0; i < 256; ++i) {
        u32 v = i;
        for (u32 j = 0; j < 8; ++j)
            v = (v >> 1) ^ ((v & 1) ? 0xedb88320u : 0);
        lookup[i] = v;
    }
    int err[3];
    void *ctx = FDICreate(allocate, release, open_cab, read_cab, consume, close_cab, seek_cab, -1, err);
    if (!ctx) return 1;
    for (unsigned i = 0; i < 4; ++i) {
        crc = ~0u;
        bytes = members = remaining = 0;
        if (!FDICopy(ctx, expected[i].path, "C:\\Users\\Default\\Office\\Data\\", 0, notice, 0, 0))
            return 10 * (i + 1) + err[0];
        if (members != expected[i].members || bytes != expected[i].bytes || ~crc != expected[i].crc)
            return 60 + i;
    }
    return FDIDestroy(ctx) && !allocations ? 0 : 2;
}
