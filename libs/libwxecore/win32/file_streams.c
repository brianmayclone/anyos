// SPDX-License-Identifier: MIT
// The streams of a file and its size on the disk, for PE32 and PE32+. A file
// of anyOS has one stream with its data, and is never compressed or sparse.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef struct { u32 attributes, times[6], size_high, size_low; } FileFacts;
typedef struct { u32 size_low, size_high; u16 name[296]; } StreamData;
_Static_assert(sizeof(StreamData) == 600, "WIN32_FIND_STREAM_DATA");
DISPATCH_IMPORT int __stdcall GetFileAttributesExW(const u16 *, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
enum { NO_MORE = 38, FOLDER = 16 }; // ERROR_HANDLE_EOF

uintptr_t WIN(FindFirstStreamW, 16) FindFirstStreamW(const u16 *name, int level, StreamData *out, u32 flags) {
    static const u16 data[] = L"::$DATA";
    u32 found[148]; // WIN32_FIND_DATAW
    FileFacts f;
    if (!name || !out || level || flags) return SetLastError(87), UINTPTR_MAX;
    if (!GetFileAttributesExW(name, 0, &f)) return UINTPTR_MAX;
    if (f.attributes & FOLDER) return SetLastError(NO_MORE), UINTPTR_MAX;
    // The handle of a search for the file itself, which FindClose takes.
    uintptr_t handle = FindFirstFileW(name, found);
    if (handle == UINTPTR_MAX) return handle;
    out->size_low = f.size_low, out->size_high = f.size_high;
    for (u32 i = 0; i < sizeof data / sizeof *data; ++i) out->name[i] = data[i];
    return handle;
}
int WIN(FindNextStreamW, 8) FindNextStreamW(uintptr_t handle, StreamData *out) {
    SetLastError(handle && handle != UINTPTR_MAX && out ? NO_MORE : 87);
    return 0;
}

u32 WIN(GetCompressedFileSizeW, 8) GetCompressedFileSizeW(const u16 *name, u32 *high) {
    FileFacts f;
    if (!name) return SetLastError(87), UINT32_MAX;
    if (!GetFileAttributesExW(name, 0, &f)) return UINT32_MAX;
    if (high) *high = f.size_high;
    SetLastError(0); // tells a size of 0xffffffff from a failure
    return f.size_low;
}
u32 WIN(GetCompressedFileSizeA, 8) GetCompressedFileSizeA(const char *name, u32 *high) {
    u16 wide[520];
    if (!name || !MultiByteToWideChar(0, 0, name, -1, wide, 520)) return SetLastError(87), UINT32_MAX;
    return GetCompressedFileSizeW(wide, high);
}
