// SPDX-License-Identifier: MIT
// Smaller PE32+ kernel functions on top of the wide and native ones.
#include "win32/dispatcher.h"
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT uintptr_t CreateFileMappingW(uintptr_t, const void *, u32, u32, u32, const u16 *);
DISPATCH_IMPORT void *WxeMapViewAt(uintptr_t, u32, u32, u32, uintptr_t, void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT int DeleteFileW(const u16 *);
DISPATCH_IMPORT int SetCurrentDirectoryW(const u16 *);
DISPATCH_IMPORT int SetEnvironmentVariableW(const u16 *, const u16 *);
DISPATCH_IMPORT u32 GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);

EXPORT void *MapViewOfFileEx(uintptr_t section, u32 access, u32 high, u32 low, uintptr_t bytes, void *base) {
    return WxeMapViewAt(section, access, high, low, bytes, base);
}
EXPORT void *MapViewOfFileFromApp(uintptr_t section, u32 access, uint64_t offset, uintptr_t bytes) {
    return WxeMapViewAt(section, access, (u32)(offset >> 32), (u32)offset, bytes, NULL);
}
EXPORT uintptr_t CreateFileMappingFromApp(uintptr_t file, const void *security, u32 protection, uint64_t size,
                                          const u16 *name) {
    return CreateFileMappingW(file, security, protection, (u32)(size >> 32), (u32)size, name);
}

// WXE has no debugger interface.
EXPORT int IsDebuggerPresent(void) { return 0; }
EXPORT int CheckRemoteDebuggerPresent(uintptr_t process, int *present) {
    if (!process || !present) {
        SetLastError(87);
        return 0;
    }
    *present = 0;
    return 1;
}
EXPORT void DebugBreak(void) { __asm__ volatile("int3"); }
// x86 keeps instruction fetches coherent with stores.
EXPORT int FlushInstructionCache(uintptr_t process, const void *base, uintptr_t size) {
    (void)base, (void)size;
    if (process) return 1;
    SetLastError(6);
    return 0;
}

static u16 *widen(const char *text) {
    int n = text ? MultiByteToWideChar(0, 0, text, -1, NULL, 0) : 0;
    u16 *out = n > 0 ? HeapAlloc(GetProcessHeap(), 0, (uintptr_t)n * 2) : NULL;
    if (out) MultiByteToWideChar(0, 0, text, -1, out, n);
    else SetLastError(n > 0 ? 8 : 87);
    return out;
}
static void drop(void *text) {
    if (text) HeapFree(GetProcessHeap(), 0, text);
}
EXPORT int DeleteFileA(const char *path) {
    u16 *wide = widen(path);
    int ok = wide && DeleteFileW(wide);
    drop(wide);
    return ok;
}
EXPORT int SetCurrentDirectoryA(const char *path) {
    u16 *wide = widen(path);
    int ok = wide && SetCurrentDirectoryW(wide);
    drop(wide);
    return ok;
}
EXPORT int SetEnvironmentVariableA(const char *key, const char *value) {
    u16 *name = widen(key), *text = name && value ? widen(value) : NULL;
    int ok = name && (text || !value) && SetEnvironmentVariableW(name, text);
    drop(text);
    drop(name);
    return ok;
}
// The result excludes the terminator, a required size includes it.
EXPORT u32 GetFullPathNameA(const char *path, u32 capacity, char *out, char **part) {
    if (part) *part = NULL;
    u16 *wide = widen(path), *full = NULL;
    u32 units = wide ? GetFullPathNameW(wide, 0, NULL, NULL) : 0, bytes = 0;
    if (units) full = HeapAlloc(GetProcessHeap(), 0, (uintptr_t)units * 2);
    if (full && GetFullPathNameW(wide, units, full, NULL)) {
        bytes = (u32)WideCharToMultiByte(0, 0, full, -1, NULL, 0, NULL, NULL);
        if (bytes && out && bytes <= capacity) {
            WideCharToMultiByte(0, 0, full, -1, out, (int)capacity, NULL, NULL);
            --bytes;
            if (part && bytes && out[bytes - 1] != '\\') {
                *part = out;
                for (u32 i = 0; i < bytes; ++i)
                    if (out[i] == '\\') *part = out + i + 1;
            }
        }
    }
    drop(full);
    drop(wide);
    return bytes;
}

// The length of a root that the path functions must not shorten.
extern long PathCchSkipRoot(const u16 *, const u16 **);
static uintptr_t root(const u16 *path) {
    const u16 *end;
    return PathCchSkipRoot(path, &end) >= 0 ? (uintptr_t)(end - path) : 0;
}
// S_OK when something was removed, S_FALSE otherwise.
EXPORT u32 PathCchRemoveBackslash(u16 *path, uintptr_t units) {
    uintptr_t n = 0;
    if (!path || !units || units > 0x8000) return 0x80070057;
    while (n < units && path[n]) ++n;
    if (n == units) return 0x80070057;
    if (!n || path[n - 1] != '\\' || n <= root(path)) return 1;
    path[n - 1] = 0;
    return 0;
}
EXPORT u32 PathCchRemoveFileSpec(u16 *path, uintptr_t units) {
    uintptr_t n = 0;
    if (!path || !units || units > 0x8000) return 0x80070057;
    while (n < units && path[n]) ++n;
    if (n == units) return 0x80070057;
    uintptr_t keep = root(path), end = n;
    while (end > keep && path[end - 1] != '\\') --end;
    while (end > keep && path[end - 1] == '\\') --end;
    if (end == n) return 1;
    path[end] = 0;
    return 0;
}

// The ANSI code page of WXE is UTF-8 or a single-byte page, without lead bytes.
EXPORT int IsDBCSLeadByte(unsigned char value) { return (void)value, 0; }
EXPORT int IsDBCSLeadByteEx(u32 page, unsigned char value) {
    switch (page) {
    case 932: return (value >= 0x81 && value <= 0x9f) || (value >= 0xe0 && value <= 0xfc);
    case 936: case 949: case 950: return value >= 0x81 && value <= 0xfe;
    default: return 0;
    }
}
