// SPDX-License-Identifier: MIT
// What the compute and ray tracing parts of graphics drivers import beyond other programs.
// anyOS shows a single NUMA node.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef uint8_t u8;
typedef struct {
    u16 length, capacity; // in bytes
    u16 *buffer;
} String;
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT uintptr_t CreateFileMappingW(uintptr_t, const void *, u32, u32, u32, const u16 *);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT uintptr_t LocalFree(uintptr_t);
u32 GetActiveProcessorCount(u16);
DISPATCH_IMPORT int ReplaceFileW(const u16 *, const u16 *, const u16 *, u32, void *, void *);
int LookupAccountNameW(const u16 *, const u16 *, void *, u32 *, u16 *, u32 *, u32 *);
int ConvertSidToStringSidW(const void *, u16 **);

static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
// A missing text stays missing.
static int widen(const char *text, u16 *out, int room, const u16 **wide) {
    *wide = text ? out : NULL;
    return !text || MultiByteToWideChar(0, 0, text, -1, out, room) || fail(206); // ERROR_FILENAME_EXCED_RANGE
}

EXPORT int GetNumaProcessorNode(u8 processor, u8 *node) {
    if (!node) return fail(87);
    const int known = processor < GetActiveProcessorCount(0);
    *node = known ? 0 : 0xff;
    return known || fail(87);
}

static const u32 ANY_NODE = 0xffffffff;
EXPORT uintptr_t CreateFileMappingNumaW(uintptr_t file, const void *security, u32 protect, u32 high, u32 low, const u16 *name, u32 node) {
    return node && node != ANY_NODE ? (uintptr_t)fail(87) : CreateFileMappingW(file, security, protect, high, low, name);
}
EXPORT uintptr_t CreateFileMappingNumaA(uintptr_t file, const void *security, u32 protect, u32 high, u32 low, const char *name, u32 node) {
    u16 room[260];
    const u16 *wide;
    return widen(name, room, 260, &wide) ? CreateFileMappingNumaW(file, security, protect, high, low, wide, node) : 0;
}

EXPORT int ReplaceFileA(const char *to, const char *from, const char *backup, u32 flags, void *exclude, void *reserved) {
    u16 rooms[3][260];
    const u16 *wide[3];
    if (!to || !from) return fail(87);
    return widen(to, rooms[0], 260, &wide[0]) && widen(from, rooms[1], 260, &wide[1]) && widen(backup, rooms[2], 260, &wide[2]) &&
           ReplaceFileW(wide[0], wide[1], wide[2], flags, exclude, reserved);
}

EXPORT int LookupAccountNameA(const char *system, const char *name, void *sid, u32 *bytes, char *domain, u32 *domain_len, u32 *use) {
    u16 host[260], account[520], authority[257];
    const u16 *on, *who;
    if (!name || !bytes || !domain_len || !use) return fail(87);
    if (!widen(system, host, 260, &on) || !widen(name, account, 520, &who)) return 0;
    _Alignas(4) u8 found[68]; // SECURITY_MAX_SID_SIZE
    u32 size = sizeof found, units = 257;
    if (!LookupAccountNameW(on, who, found, &size, authority, &units, use)) return 0;
    const u32 letters = (u32)WideCharToMultiByte(0, 0, authority, -1, NULL, 0, NULL, NULL);
    if (!sid || *bytes < size || !domain || *domain_len < letters) {
        *bytes = size, *domain_len = letters;
        return fail(122); // ERROR_INSUFFICIENT_BUFFER
    }
    for (u32 i = 0; i < size; ++i) ((u8 *)sid)[i] = found[i];
    WideCharToMultiByte(0, 0, authority, -1, domain, (int)letters, NULL, NULL);
    *bytes = size, *domain_len = letters - 1;
    return 1;
}

// With `allocate` the caller releases the text with RtlFreeUnicodeString.
EXPORT u32 RtlConvertSidToUnicodeString(String *out, const void *sid, u8 allocate) {
    enum { INVALID_SID = 0xc0000078, NO_MEMORY = 0xc0000017, OVERFLOW = 0x80000005 };
    u16 *text;
    if (!ConvertSidToStringSidW(sid, &text)) return INVALID_SID;
    u32 units = 0, status = 0;
    while (text[units]) ++units;
    const u16 bytes = (u16)(2 * units);
    if (allocate) {
        out->buffer = HeapAlloc(GetProcessHeap(), 0, bytes + 2u);
        out->capacity = bytes + 2;
        if (!out->buffer) status = NO_MEMORY;
    } else if (out->capacity < bytes) {
        status = OVERFLOW;
    }
    if (!status) {
        for (u32 i = 0; i < units; ++i) out->buffer[i] = text[i];
        if (out->capacity >= bytes + sizeof(u16)) out->buffer[units] = 0;
        out->length = bytes;
    }
    LocalFree((uintptr_t)text);
    return status;
}
