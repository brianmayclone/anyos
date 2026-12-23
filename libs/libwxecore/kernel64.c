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

// No domain or local group policy reaches WXE. A registration is valid and
// its event never becomes signaled, as on a computer without changes.
__declspec(dllimport) int ResetEvent(uintptr_t);
EXPORT int RegisterGPNotification(uintptr_t event, int machine) { return (void)machine, ResetEvent(event); }
EXPORT int UnregisterGPNotification(uintptr_t event) { return event ? 1 : (SetLastError(87), 0); }
__declspec(dllimport) uintptr_t CreateMutexW(const void *, int, const u16 *);
__declspec(dllimport) int CloseHandle(uintptr_t);
// There is no writer to exclude. Each section only needs its own handle.
EXPORT uintptr_t EnterCriticalPolicySection(int machine) { return (void)machine, CreateMutexW(NULL, 0, NULL); }
EXPORT int LeaveCriticalPolicySection(uintptr_t section) { return CloseHandle(section); }

// Names of threads, for diagnostics. Entries of ended threads are reused last.
enum { THREAD_NAMES = 256 };
static struct { u32 tid; u16 *text; } thread_names[THREAD_NAMES];
static u32 thread_name_lock, thread_name_next;
__declspec(dllimport) u32 GetCurrentThreadId(void);
__declspec(dllimport) void *LocalAlloc(u32, uintptr_t);
u32 GetThreadId(uintptr_t);
static void names_enter(void) { while (__atomic_exchange_n(&thread_name_lock, 1, __ATOMIC_ACQUIRE)) Sleep(0); }
static void names_leave(void) { __atomic_store_n(&thread_name_lock, 0, __ATOMIC_RELEASE); }
static uintptr_t units(const u16 *text) {
    uintptr_t n = 0;
    while (text[n]) ++n;
    return n;
}
static void copy(u16 *out, const u16 *in, uintptr_t n) { while (n--) *out++ = *in++; }
EXPORT u32 SetThreadDescription(uintptr_t thread, const u16 *text) {
    u32 tid = GetThreadId(thread);
    if (!tid) return 0xd0000008u; // HRESULT_FROM_NT(STATUS_INVALID_HANDLE)
    uintptr_t n = text ? units(text) : 0;
    if (n > 32767) return 0x80070057u;
    u16 *next = HeapAlloc(GetProcessHeap(), 0, 2 * n + 2), *old;
    if (!next) return 0x8007000eu;
    copy(next, text, n);
    next[n] = 0;
    names_enter();
    unsigned slot = 0;
    while (slot < THREAD_NAMES && thread_names[slot].tid != tid) ++slot;
    if (slot == THREAD_NAMES) slot = thread_name_next++ % THREAD_NAMES;
    old = thread_names[slot].text;
    thread_names[slot].tid = tid;
    thread_names[slot].text = next;
    names_leave();
    drop(old);
    return 0;
}
EXPORT u32 GetThreadDescription(uintptr_t thread, u16 **out) {
    if (!out) return 0x80070057u;
    *out = NULL;
    u32 tid = GetThreadId(thread);
    if (!tid) return 0xd0000008u;
    names_enter();
    const u16 *text = L"";
    for (unsigned i = 0; i < THREAD_NAMES; ++i)
        if (thread_names[i].tid == tid) text = thread_names[i].text;
    uintptr_t n = units(text) + 1;
    u16 *result = LocalAlloc(0, 2 * n);
    if (result) copy(result, text, n);
    names_leave();
    *out = result;
    return result ? 0x10000000u : 0x8007000eu; // HRESULT_FROM_NT(STATUS_SUCCESS)
}
// The scheduler never boosts a thread dynamically, whatever the preference.
EXPORT int GetThreadPriorityBoost(uintptr_t thread, int *disabled) {
    if (!disabled) return SetLastError(87), 0;
    if (!GetThreadId(thread)) return 0;
    *disabled = 1;
    return 1;
}
EXPORT int SetThreadPriorityBoost(uintptr_t thread, int disable) { return (void)disable, GetThreadId(thread) != 0; }
