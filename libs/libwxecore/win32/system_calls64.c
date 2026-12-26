// SPDX-License-Identifier: MIT
// PE32+: devices, console input, resources of files, activity identifiers.
#include "calls64.h"

u32 QueryDosDeviceW(const u16 *, u16 *, u32);
int FindNLSStringEx(const u16 *, u32, const u16 *, int, const u16 *, int, int *, const void *, const void *, intptr_t);
DISPATCH_IMPORT int LCIDToLocaleName(u32, u16 *, int, u32);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
DISPATCH_IMPORT u32 ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 FlsAlloc(void(__stdcall *)(void *));
DISPATCH_IMPORT void *FlsGetValue(u32);
DISPATCH_IMPORT int FlsSetValue(u32, void *);
DISPATCH_IMPORT int FlsFree(u32);
u32 __stdcall CoCreateGuid(void *);

EXPORT u32 QueryDosDeviceA(const char *name, char *out, u32 size) {
    u16 wide[16], result[256];
    if (name && !MultiByteToWideChar(0, 0, name, -1, wide, 16)) return (u32)fail_with(2);
    u32 n = QueryDosDeviceW(name ? wide : NULL, result, 256);
    if (!n) return 0;
    if (!out || n > size) return (u32)fail_with(122);
    for (u32 i = 0; i < n; ++i) out[i] = (char)result[i]; // ASCII device names
    return n;
}
EXPORT u32 ExpandEnvironmentStringsA(const char *text, char *out, u32 size) {
    if (!text) return (u32)fail_with(87);
    int units = MultiByteToWideChar(0, 0, text, -1, NULL, 0);
    u16 *wide = malloc(2 * (size_t)units);
    if (!wide) return (u32)fail_with(8);
    MultiByteToWideChar(0, 0, text, -1, wide, units);
    u32 need = ExpandEnvironmentStringsW(wide, NULL, 0), bytes = 0;
    u16 *full = need ? malloc(2 * (size_t)need) : NULL;
    if (full && ExpandEnvironmentStringsW(wide, full, need)) {
        bytes = (u32)WideCharToMultiByte(0, 0, full, -1, NULL, 0, NULL, NULL);
        if (out && bytes <= size) WideCharToMultiByte(0, 0, full, -1, out, (int)size, NULL, NULL);
    }
    free(full);
    free(wide);
    return bytes;
}
EXPORT int FindNLSString(u32 lcid, u32 flags, const u16 *s, int n, const u16 *v, int m, int *found) {
    u16 name[85];
    if (!LCIDToLocaleName(lcid, name, 85, 0)) return fail_with(87) - 1;
    return FindNLSStringEx(name, flags, s, n, v, m, found, NULL, NULL, 0);
}
EXPORT Handle BeginUpdateResourceW(const u16 *file, int clear) {
    (void)clear;
    return (Handle)fail_with(file ? 50 : 87);
}
EXPORT int UpdateResourceW(Handle h, const u16 *type, const u16 *name, u16 language, void *data, u32 n) {
    (void)h, (void)type, (void)name, (void)language, (void)data, (void)n;
    return fail_with(6);
}
EXPORT int EndUpdateResourceW(Handle h, int discard) {
    (void)h, (void)discard;
    return fail_with(6);
}
EXPORT int DeleteVolumeMountPointW(const u16 *path) { return fail_with(path ? 4390 : 87); } // not a reparse point
EXPORT int EncryptFileW(const u16 *path) { return fail_with(path ? 50 : 87); }
static void __stdcall forget_activity(void *id) { free(id); }
EXPORT u32 EventActivityIdControl(u32 code, void *guid) {
    static u32 slot = UINT32_MAX;
    typedef struct { uint64_t a, b; } Id;
    Id id = {0, 0}, *mine, *given = guid;
    if (!guid || code < 1 || code > 5) return 87;
    if (code == 3) return CoCreateGuid(guid) ? 8 : 0;
    u32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        u32 fresh = FlsAlloc(forget_activity);
        if (fresh == UINT32_MAX) return 8;
        if (__atomic_compare_exchange_n(&slot, &index, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) index = fresh;
        else FlsFree(fresh);
    }
    mine = FlsGetValue(index);
    if (!mine) {
        if (!(mine = malloc(sizeof *mine))) return 8;
        *mine = id;
        if (!FlsSetValue(index, mine)) {
            free(mine);
            return 8;
        }
    }
    id = *mine;
    if (code == 2 || code == 4) *mine = *given;
    if (code == 5 && CoCreateGuid(mine)) return 8;
    if (code != 2) *given = id;
    return 0;
}


int fail_with(u32 error) {
    SetLastError(error);
    return 0;
}
// Only 32-bit programs have a redirection to switch off.
EXPORT int Wow64DisableWow64FsRedirection(void **old) { return (void)old, fail_with(1); }
EXPORT int Wow64RevertWow64FsRedirection(void *old) { return (void)old, fail_with(1); }
