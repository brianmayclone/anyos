// SPDX-License-Identifier: MIT
// Software restriction levels. anyOS has no such policies, so every program
// and script belongs to the fully trusted level, as on Windows by default.
#include "dispatcher.h"

enum { TRUSTED = 0x40000, DISALLOWED = 0, NULL_IF_EQUAL = 1, COMPARE_ONLY = 2 };
typedef struct { u32 tag, id; } Level;
static const u32 LEVEL = 0x4c464153; // "SAFL"
void *__stdcall LocalAlloc(u32, size_t);
void *__stdcall LocalFree(void *);
int __stdcall OpenProcessToken(uintptr_t, u32, uintptr_t *);
int __stdcall OpenThreadToken(uintptr_t, u32, int, uintptr_t *);
uintptr_t __stdcall GetCurrentProcess(void);
int __stdcall DuplicateTokenEx(uintptr_t, u32, const void *, int, int, uintptr_t *);
u32 __stdcall GetLastError(void);
int __stdcall CloseHandle(uintptr_t);

static int refuse(u32 error) {
    SetLastError(error);
    return 0;
}
static int is_level(const Level *level) { return level && level->tag == LEVEL; }

int WIN(SaferCreateLevel, 20) SaferCreateLevel(u32 scope, u32 id, u32 flags, Level **out, void *reserved) {
    if (!out || (scope != 1 && scope != 2) || flags != 1 || reserved) return refuse(87);
    *out = NULL;
    if (id != TRUSTED && id != DISALLOWED && id != 0x1000 && id != 0x10000 && id != 0x20000) return refuse(87);
    Level *level = LocalAlloc(0x40, sizeof *level);
    if (!level) return refuse(8);
    *level = (Level){LEVEL, id};
    *out = level;
    return 1;
}
// Script hosts name their group of rules in the last parameter.
int WIN(SaferIdentifyLevel, 16) SaferIdentifyLevel(u32 count, const void *properties, Level **out, const u16 *group) {
    (void)group;
    if (!out || (count && !properties)) return refuse(87);
    return SaferCreateLevel(1, TRUSTED, 1, out, NULL);
}
int WIN(SaferCloseLevel, 4) SaferCloseLevel(Level *level) {
    if (!is_level(level)) return refuse(6);
    level->tag = 0;
    LocalFree(level);
    return 1;
}
int WIN(SaferComputeTokenFromLevel, 20)
SaferComputeTokenFromLevel(const Level *level, uintptr_t in, uintptr_t *out, u32 flags, void *reserved) {
    if (!is_level(level)) return refuse(6);
    if (level->id == DISALLOWED) return refuse(1260); // ERROR_ACCESS_DISABLED_BY_POLICY
    if (level->id != TRUSTED) return refuse(50); // no restricted tokens
    if (flags & COMPARE_ONLY) { // which of both tokens has more rights: neither
        if (!reserved) return refuse(87);
        *(u32 *)reserved = 0;
        return 1;
    }
    if (!out) return refuse(87);
    *out = 0;
    if (flags & NULL_IF_EQUAL) return 1; // the level takes nothing away
    uintptr_t own = 0;
    if (!in && !OpenThreadToken((uintptr_t)-2, 10, 1, &own) && !OpenProcessToken(GetCurrentProcess(), 10, &own)) return 0;
    const int done = DuplicateTokenEx(in ? in : own, 0, NULL, 2, 1, out);
    const u32 error = done ? 0 : GetLastError();
    if (own) CloseHandle(own);
    return done ? done : refuse(error);
}
int WIN(SaferGetLevelInformation, 20) SaferGetLevelInformation(const Level *level, int kind, void *out, u32 size, u32 *needed) {
    if (!is_level(level)) return refuse(6);
    if (kind != 1) return refuse(50); // SaferObjectLevelId
    if (needed) *needed = 4;
    if (!out || size < 4) return refuse(122);
    *(u32 *)out = level->id;
    return 1;
}
