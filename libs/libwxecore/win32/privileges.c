// SPDX-License-Identifier: MIT
// The names of the Windows privileges and the question whether a token has
// them enabled. Which ones a token holds is decided in token.c.
#include "dispatcher.h"
int __stdcall GetTokenInformation(uintptr_t, u32, void *, u32, u32 *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT void __stdcall SetLastError(u32);

// Privileges have their documented values, the first one is 2.
static const char names[] = "CreateToken\0AssignPrimaryToken\0LockMemory\0IncreaseQuota\0MachineAccount\0Tcb\0"
    "Security\0TakeOwnership\0LoadDriver\0SystemProfile\0Systemtime\0ProfileSingleProcess\0"
    "IncreaseBasePriority\0CreatePagefile\0CreatePermanent\0Backup\0Restore\0Shutdown\0Debug\0Audit\0"
    "SystemEnvironment\0ChangeNotify\0RemoteShutdown\0Undock\0SyncAgent\0EnableDelegation\0ManageVolume\0"
    "Impersonate\0CreateGlobal\0TrustedCredManAccess\0Relabel\0IncreaseWorkingSet\0TimeZone\0"
    "CreateSymbolicLink\0DelegateSessionUserImpersonate\0";
enum { FIRST = 2, SHORT = 122, NONE = 1313 }; // ERROR_NO_SUCH_PRIVILEGE

static int error(u32 code) {
    SetLastError(code);
    return 0;
}
int WIN(LookupPrivilegeValueW, 12) LookupPrivilegeValueW(const u16 *system, const u16 *name, u32 *luid) {
    if (!name || !luid) return error(87);
    if (system && *system) return error(50);
    u32 value = FIRST;
    for (const char *p = names; *p; ++value) {
        const u16 *s = name;
        const char *parts[] = {"Se", p, "Privilege"};
        int same = 1;
        for (unsigned i = 0; i < 3; ++i)
            for (const char *q = parts[i]; *q && same; ++q, ++s)
                same = *s < 128 && (*s | 32) == (*q | 32);
        if (same && !*s) {
            luid[0] = value;
            luid[1] = 0;
            return 1;
        }
        while (*p++) {}
    }
    return error(NONE);
}
#ifdef _M_IX86
int WIN(LookupPrivilegeValueA, 12) LookupPrivilegeValueA(const char *system, const char *name, u32 *luid) {
    u16 wide[64], host[2] = {system && *system ? 'x' : 0};
    if (!name) return error(87);
    if (!MultiByteToWideChar(0, 0, name, -1, wide, 64)) return error(NONE);
    return LookupPrivilegeValueW(host, wide, luid);
}
#endif

// The size counts characters, on success without the terminator.
static int name_of(const u32 *luid, void *out, u32 *size, int wide) {
    if (!luid || !size) return error(87);
    const char *p = names;
    for (u32 value = FIRST; *p && (luid[1] || luid[0] != value); ++value)
        while (*p++) {}
    if (!*p) return error(NONE);
    const char *parts[] = {"Se", p, "Privilege"};
    u32 length = 0;
    for (unsigned i = 0; i < 3; ++i)
        for (const char *q = parts[i]; *q; ++q) ++length;
    if (!out || *size <= length) {
        *size = length + 1;
        return error(SHORT);
    }
    u32 at = 0;
    for (unsigned i = 0; i < 3; ++i)
        for (const char *q = parts[i]; *q; ++q, ++at)
            if (wide) ((u16 *)out)[at] = (unsigned char)*q;
            else ((char *)out)[at] = *q;
    if (wide) ((u16 *)out)[at] = 0;
    else ((char *)out)[at] = 0;
    *size = length;
    return 1;
}
int WIN(LookupPrivilegeNameW, 16) LookupPrivilegeNameW(const u16 *system, const u32 *luid, u16 *out, u32 *size) {
    return system && *system ? error(50) : name_of(luid, out, size, 1);
}
int WIN(LookupPrivilegeNameA, 16) LookupPrivilegeNameA(const char *system, const u32 *luid, char *out, u32 *size) {
    return system && *system ? error(50) : name_of(luid, out, size, 0);
}

// PRIVILEGE_SET: the count, whether all are needed, then value and attributes.
int WIN(PrivilegeCheck, 12) PrivilegeCheck(uintptr_t token, u32 *set, int *result) {
    enum { ALL_NECESSARY = 1, ENABLED = 2, HELD = 16 };
    const u32 USED = 0x80000000u;
    u32 held[1 + 3 * HELD], bytes;
    if (!set || !result) return error(998); // ERROR_NOACCESS
    if (!GetTokenInformation(token, 3, held, sizeof held, &bytes)) return 0;
    u32 found = 0;
    for (u32 i = 0; i < set[0]; ++i) {
        u32 *want = set + 2 + 3 * i;
        for (u32 k = 0; k < held[0]; ++k) {
            const u32 *have = held + 1 + 3 * k;
            if (have[0] != want[0] || have[1] != want[1] || !(have[2] & ENABLED)) continue;
            want[2] |= USED;
            ++found;
            break;
        }
    }
    *result = set[1] & ALL_NECESSARY ? found == set[0] : found != 0;
    return 1;
}
