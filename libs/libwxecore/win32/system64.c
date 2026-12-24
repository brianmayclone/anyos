// SPDX-License-Identifier: MIT
// PE32+ system functions that only PE32 programs had so far: ANSI forms,
// process lists, power plans, processor sets and shell file operations.
#include "dispatcher.h"
typedef uint8_t u8;
#define EXPORT __declspec(dllexport)
u32 GetLastError(void);
void *malloc(size_t);
void free(void *);
void *LocalAlloc(u32, size_t);
int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
// A missing string stays missing. *ok is cleared when the text does not fit.
static const u16 *wide(const char *s, u16 *out, int cap, int *ok) {
    if (!s) return NULL;
    if (!MultiByteToWideChar(0, 0, s, -1, out, cap)) *ok = 0;
    return out;
}

// Services, privileges and the registry

uintptr_t OpenSCManagerW(const u16 *, const u16 *, u32);
uintptr_t OpenServiceW(uintptr_t, const u16 *, u32);
int StartServiceW(uintptr_t, u32, const u16 **);
int LookupPrivilegeValueW(const u16 *, const u16 *, u32 *);
long RegCreateKeyExW(uintptr_t, const u16 *, u32, const u16 *, u32, u32, const void *, uintptr_t *, u32 *);
EXPORT uintptr_t OpenSCManagerA(const char *machine, const char *db, u32 access) {
    u16 m[260], d[64];
    int ok = 1;
    const u16 *wm = wide(machine, m, 260, &ok), *wd = wide(db, d, 64, &ok);
    return ok ? OpenSCManagerW(wm, wd, access) : (uintptr_t)fail(87);
}
EXPORT uintptr_t OpenServiceA(uintptr_t manager, const char *name, u32 access) {
    u16 n[260];
    int ok = 1;
    const u16 *w = wide(name, n, 260, &ok);
    return ok ? OpenServiceW(manager, w, access) : (uintptr_t)fail(123); // ERROR_INVALID_NAME
}
EXPORT int StartServiceA(uintptr_t service, u32 count, const char **args) {
    u16 text[1024];
    const u16 *list[16];
    int used = 0;
    if (count > 16 || (count && !args)) return fail(87);
    for (u32 i = 0; i < count; ++i) {
        int n = args[i] ? MultiByteToWideChar(0, 0, args[i], -1, text + used, 1024 - used) : 0;
        if (!n) return fail(87);
        list[i] = text + used;
        used += n;
    }
    return StartServiceW(service, count, count ? list : NULL);
}
EXPORT int LookupPrivilegeValueA(const char *system, const char *name, u32 *luid) {
    u16 text[64], host[2] = {system && *system ? 'x' : 0};
    if (!name) return fail(87);
    if (!MultiByteToWideChar(0, 0, name, -1, text, 64)) return fail(1313); // ERROR_NO_SUCH_PRIVILEGE
    return LookupPrivilegeValueW(host, text, luid);
}
EXPORT int ImpersonateSelf(u32 level) { return (void)level, fail(120); }
EXPORT int AccessCheck(void *descriptor, uintptr_t token, u32 access, void *map, void *set, u32 *bytes, u32 *granted,
                       int *status) {
    (void)descriptor, (void)token, (void)access, (void)map, (void)set, (void)bytes;
    if (granted) *granted = 0;
    if (status) *status = 0;
    return fail(120);
}
EXPORT u32 SetEntriesInAclA(u32 count, void *entries, void *old, void **out) {
    (void)count, (void)entries, (void)old;
    if (out) *out = NULL;
    return 120;
}
EXPORT long RegCreateKeyW(uintptr_t key, const u16 *name, uintptr_t *out) {
    static const u16 none[1];
    return out ? RegCreateKeyExW(key, name ? name : none, 0, NULL, 0, 0x02000000, NULL, out, NULL) : 87;
}
EXPORT long RegConnectRegistryW(const u16 *machine, uintptr_t root, uintptr_t *out) {
    if (!out) return 87;
    if (machine && *machine) return 53; // ERROR_BAD_NETPATH
    if ((u32)root != 0x80000002u && (u32)root != 0x80000003u) return 6;
    *out = root;
    return 0;
}
EXPORT long RegLoadKeyW(uintptr_t key, const u16 *name, const u16 *file) {
    return (void)key, (void)name, (void)file, 1314; // ERROR_PRIVILEGE_NOT_HELD
}

// Files and volumes

int GetDiskFreeSpaceExW(const u16 *, uint64_t *, uint64_t *, uint64_t *);
int MoveFileExA(const char *, const char *, u32);
int CopyFileExW(const u16 *, const u16 *, void *, void *, int *, u32);
int PathAppendW(u16 *, const u16 *);
EXPORT int GetDiskFreeSpaceExA(const char *dir, uint64_t *available, uint64_t *total, uint64_t *free_bytes) {
    u16 path[1024];
    int ok = 1;
    const u16 *w = wide(dir, path, 1024, &ok);
    return ok ? GetDiskFreeSpaceExW(w, available, total, free_bytes) : 0;
}
EXPORT int MoveFileA(const char *from, const char *to) {
    return MoveFileExA(from, to, 2); // MOVEFILE_COPY_ALLOWED, no replacement
}
typedef struct {
    u32 size, flags;
    int *cancel;
    void *routine, *context;
} CopyParameters;
EXPORT u32 CopyFile2(const u16 *from, const u16 *to, const CopyParameters *p) {
    if (p && p->size < sizeof *p) return 0x80070057u;
    if (p && p->routine) return 0x80004001u; // its messages differ from CopyFileEx
    if (CopyFileExW(from, to, NULL, NULL, p ? p->cancel : NULL, p ? p->flags : 0)) return 0;
    u32 error = GetLastError();
    return error ? 0x80070000u | (error & 0xffff) : 0x80004005u;
}
EXPORT int PathAppendA(char *path, const char *more) {
    u16 whole[260], part[260];
    if (!path || !more || !MultiByteToWideChar(0, 0, path, -1, whole, 260) ||
        !MultiByteToWideChar(0, 0, more, -1, part, 260) || !PathAppendW(whole, part)) return 0;
    return WideCharToMultiByte(0, 0, whole, -1, path, 260, NULL, NULL) != 0;
}
// Volumes are known by drive letter only and have no volume names.
EXPORT uintptr_t FindFirstVolumeW(u16 *name, u32 cap) {
    if (name && cap) *name = 0;
    fail(18);
    return UINTPTR_MAX;
}
EXPORT uintptr_t ReOpenFile(uintptr_t file, u32 access, u32 share, u32 flags) {
    (void)file, (void)access, (void)share, (void)flags;
    fail(120);
    return UINTPTR_MAX;
}

// Processes and processors

int Process32FirstW(uintptr_t, void *);
int Process32NextW(uintptr_t, void *);
typedef struct {
    u32 size, usage, pid;
    uintptr_t heap;
    u32 module, threads, parent, priority, flags;
} ProcessEntry;
static int process(uintptr_t snapshot, void *out, int (*next)(uintptr_t, void *)) {
    struct { ProcessEntry e; u16 name[260]; } w;
    _Static_assert(offsetof(__typeof__(w), name) == 48, "tail");
    // The name follows the last field directly, inside its padding.
    enum { NAME = offsetof(ProcessEntry, flags) + 4, WIDE = 568, NARROW = 304 };
    ProcessEntry *entry = out;
    if (!entry || entry->size < NARROW) return fail(24);
    w.e.size = WIDE;
    if (!next(snapshot, &w)) return 0;
    __builtin_memcpy(entry, &w, NAME);
    entry->size = NARROW;
    char *name = (char *)out + NAME;
    if (!WideCharToMultiByte(0, 0, (const u16 *)((const u8 *)&w + NAME), -1, name, 260, NULL, NULL)) *name = 0;
    return 1;
}
EXPORT int Process32First(uintptr_t snapshot, void *entry) { return process(snapshot, entry, Process32FirstW); }
EXPORT int Process32Next(uintptr_t snapshot, void *entry) { return process(snapshot, entry, Process32NextW); }
EXPORT int TerminateThread(uintptr_t thread, u32 code) { return (void)thread, (void)code, fail(120); }
EXPORT u32 SetHandleCount(u32 requested) { return requested; }

int GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);
EXPORT int GetNumaNodeProcessorMask(u8 node, uintptr_t *mask) {
    uintptr_t allowed;
    if (!mask || node) return fail(87);
    return GetProcessAffinityMask(UINTPTR_MAX, &allowed, mask);
}
typedef struct {
    u32 size, type, id;
    u16 group;
    u8 logical, core, cache, node, efficiency, flags;
    u32 reserved;
    uint64_t tag;
} CpuSet;
_Static_assert(sizeof(CpuSet) == 32, "SYSTEM_CPU_SET_INFORMATION");
int GetLogicalProcessorInformationEx(u32, void *, u32 *);
EXPORT int GetSystemCpuSetInformation(CpuSet *out, u32 size, u32 *needed, uintptr_t process_handle, u32 flags) {
    (void)process_handle;
    if (!needed || flags) return fail(87);
    uintptr_t allowed, active;
    if (!GetProcessAffinityMask(UINTPTR_MAX, &allowed, &active)) return 0;
    *needed = (u32)__builtin_popcountll(active) * sizeof(CpuSet);
    if (!out || size < *needed) return fail(122);
    u8 core[64];
    for (u32 i = 0; i < 64; ++i) core[i] = (u8)i;
    u32 bytes = 0;
    GetLogicalProcessorInformationEx(0, NULL, &bytes); // RelationProcessorCore
    u8 *list = bytes ? malloc(bytes) : NULL;
    if (list && GetLogicalProcessorInformationEx(0, list, &bytes))
        for (u32 at = 0; at + 48 <= bytes; at += *(u32 *)(list + at + 4)) {
            uint64_t mask = *(uint64_t *)(list + at + 32); // first group of the core
            if (!*(u32 *)(list + at + 4)) break;
            for (u32 i = 0; mask && i < 64; ++i)
                if (mask >> i & 1) core[i] = (u8)__builtin_ctzll(mask);
        }
    free(list);
    for (u32 i = 0; i < 64; ++i)
        if (active >> i & 1) *out++ = (CpuSet){.size = sizeof *out, .id = 0x100 + i, .logical = (u8)i, .core = core[i]};
    return 1;
}

uintptr_t CreateWaitableTimerW(const void *, int, const u16 *);
EXPORT uintptr_t CreateWaitableTimerExW(const void *attrs, const u16 *name, u32 flags, u32 access) {
    (void)access;
    if (flags & ~3u) return (uintptr_t)fail(87); // manual reset, high resolution
    return CreateWaitableTimerW(attrs, flags & 1, name);
}

// Power. One plan exists, the balanced one.
static const u8 balanced[16] = {0x22, 0x42, 0x1b, 0x38, 0x94, 0xf6, 0xf0, 0x41,
                                0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e};
EXPORT u32 PowerGetActiveScheme(uintptr_t root, void **out) {
    (void)root;
    if (!out) return 87;
    if (!(*out = LocalAlloc(0, 16))) return 8;
    __builtin_memcpy(*out, balanced, 16);
    return 0;
}
EXPORT u32 PowerReadFriendlyName(uintptr_t root, const void *scheme, const void *group, const void *setting, u16 *out,
                                 u32 *bytes) {
    static const u16 name[] = L"Balanced";
    (void)root;
    if (!bytes) return 87;
    if (!scheme || group || setting || __builtin_memcmp(scheme, balanced, 16)) return 2;
    u32 room = *bytes;
    *bytes = sizeof name;
    if (!out) return 0;
    if (room < sizeof name) return 234; // ERROR_MORE_DATA
    __builtin_memcpy(out, name, sizeof name);
    return 0;
}

// Other libraries

EXPORT u32 GetIfEntry(void *row) { return row ? 50 : 87; }
int LCMapStringW(u32, u32, const u16 *, int, u16 *, int);
EXPORT int LCMapStringA(u32 locale, u32 flags, const char *src, int n, char *out, int cap) {
    if (!src || !n || cap < 0 || (cap && !out)) return fail(87);
    int units = MultiByteToWideChar(0, 0, src, n, NULL, 0), result = 0;
    u16 *text = units > 0 ? malloc(units * sizeof(u16)) : NULL, *mapped = NULL;
    if (!text) return fail(units > 0 ? 8 : 1113);
    MultiByteToWideChar(0, 0, src, n, text, units);
    if (flags & 0x400) result = LCMapStringW(locale, flags, text, units, (u16 *)out, cap); // a byte string
    else {
        int length = LCMapStringW(locale, flags, text, units, NULL, 0);
        if (length > 0 && (mapped = malloc(length * sizeof(u16))) &&
            LCMapStringW(locale, flags, text, units, mapped, length))
            result = WideCharToMultiByte(0, 0, mapped, length, out, cap, NULL, NULL);
    }
    free(mapped);
    free(text);
    return result;
}
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, const uintptr_t *);
EXPORT int wsprintfA(char *out, const char *format, ...) {
    __builtin_ms_va_list args;
    __builtin_ms_va_start(args, format);
    // Without _CRT_INTERNAL_PRINTF_STANDARD_SNPRINTF_BEHAVIOR a full buffer
    // gives -1. The documented limit is 1024 characters.
    int n = __stdio_common_vsprintf(0, out, 1025, format, NULL, (const uintptr_t *)args);
    __builtin_ms_va_end(args);
    if (n >= 0) return n;
    out[1024] = 0;
    for (n = 0; out[n];) ++n;
    return n;
}

u32 GetFileAttributesW(const u16 *);
int SetFileAttributesW(const u16 *, u32);
uintptr_t FindFirstFileW(const u16 *, void *);
int FindNextFileW(uintptr_t, void *);
int FindClose(uintptr_t);
int CopyFileW(const u16 *, const u16 *, int);
void *GetProcessHeap(void);
void *HeapAlloc(void *, u32, size_t);
int HeapFree(void *, u32, void *);
#include "shell_files.h"
#include "process_state.h"

// The clock belongs to the system and runs at its nominal rate.

EXPORT int SetSystemTime(const void *time) { return fail(time ? 1314 : 87); } // ERROR_PRIVILEGE_NOT_HELD
EXPORT int GetSystemTimeAdjustment(u32 *adjustment, u32 *increment, int *disabled) {
    if (!adjustment || !increment || !disabled) return fail(87);
    *adjustment = *increment = 156250;
    *disabled = 1;
    return 1;
}
// Tool Help lists no modules, and no volume search is ever open.
EXPORT int Module32FirstW(uintptr_t snapshot, void *entry) { return (void)snapshot, (void)entry, fail(18); }
EXPORT int Module32NextW(uintptr_t snapshot, void *entry) { return (void)snapshot, (void)entry, fail(18); }
EXPORT int FindNextVolumeW(uintptr_t find, u16 *name, u32 cap) { return (void)find, (void)name, (void)cap, fail(18); }
EXPORT int FindVolumeClose(uintptr_t find) { return (void)find, 1; }
