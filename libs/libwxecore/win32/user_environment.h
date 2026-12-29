// SPDX-License-Identifier: MIT
// USERENV for the one persistent local profile. It is always loaded, so
// loading it only opens the user's registry root for the caller.
#pragma once
extern long __stdcall RegOpenCurrentUser(u32, uintptr_t *);
extern long __stdcall RegCloseKey(uintptr_t);
#ifdef _M_IX86
u16 *__stdcall GetEnvironmentStringsW(void);
int __stdcall FreeEnvironmentStringsW(u16 *);
static int WxeExpandProfileEnvironment(const u16 *text, u16 *out, u32 count, u32 profile) {
    return wxe_call(0x02d9, U(text), U(out), count, profile);
}
// See kernel64.c: no policy writer to exclude.
extern u32 __stdcall CreateMutexW(const void *, int, const u16 *);
u32 WIN(EnterCriticalPolicySection, 4) EnterCriticalPolicySection(int machine) { return (void)machine, CreateMutexW(NULL, 0, NULL); }
int WIN(LeaveCriticalPolicySection, 4) LeaveCriticalPolicySection(u32 section) { return dispatch_close(section); }
// Tokens of 32-bit programs carry no limits of their own.
int wxe_own_primary_token(uintptr_t handle, uint64_t *limits) {
    Token token;
    u32 current;
    if (!lookup(handle, &token)) return error(6);
    if ((token.rights & 9) != 9) return error(5);
    if (token.type != 1) return error(1309); // ERROR_BAD_TOKEN_TYPE
    if (!WxeCurrentPrincipal(&current) || current != token.principal) return error(1314);
    *limits = 0;
    return 1;
}
#else
DISPATCH_IMPORT u32 WxeEnvironmentBlock(const void *, void *, u32);
#define ENV_ALLOC sid_alloc
#define ENV_FREE sid_free
#define ENV_QUERY(dst, request) WxeEnvironmentBlock(NULL, dst, request)
#include "environment.h"
EnvironmentA WIN(GetEnvironmentStringsA, 0) GetEnvironmentStringsA(void) { return copy_environment(1); }
#endif

typedef struct {
    u32 size, flags;
    const u16 *user, *roaming, *fallback, *server, *policy;
    uintptr_t key;
} ProfileInfo;
_Static_assert(sizeof(ProfileInfo) == (sizeof(void *) == 8 ? 56 : 32), "PROFILEINFOW");

// Full query and impersonation rights, and never another user's profile.
static int profile_token(uintptr_t handle) {
    Token token;
    u32 identity;
    if (!lookup(handle, &token))
        return error(6);
    if ((token.rights & 14) != 14 || !WxeCurrentPrincipal(&identity) || token.principal != identity)
        return error(5);
    return 1;
}
int WIN(LoadUserProfileW, 8) LoadUserProfileW(uintptr_t handle, ProfileInfo *info) {
    if (!info || info->size != sizeof *info || !info->user || !*info->user)
        return error(87);
    u16 path[260];
    if (!profile_token(handle) || !current_profile(path))
        return 0;
    long status = RegOpenCurrentUser(0xf003f, &info->key);
    return status ? error((u32)status) : 1;
}
int WIN(UnloadUserProfile, 8) UnloadUserProfile(uintptr_t handle, uintptr_t key) {
    if (!profile_token(handle))
        return 0;
    long status = RegCloseKey(key);
    return status ? error((u32)status) : 1;
}

// The caller's variables, or only those the profile itself defines.
int WIN(CreateEnvironmentBlock, 12) CreateEnvironmentBlock(u16 **out, uintptr_t handle, int inherit) {
    enum { LIMIT = 32768 };
    if (!out)
        return error(87);
    *out = NULL;
    if (handle && !profile_token(handle))
        return 0;
    u16 *source = GetEnvironmentStringsW();
    u16 *block = sid_alloc((LIMIT + 2) * sizeof *block);
    if (!source || !block) {
        if (source) FreeEnvironmentStringsW(source);
        if (block) sid_free(block);
        return error(8);
    }
    u32 used = 0, status = 0;
    for (const u16 *p = source; *p && !status;) {
        u32 name = 1, n; // A leading '=' marks a hidden drive directory.
        while (p[name] && p[name] != '=') ++name;
        for (n = name; p[n]; ++n) {}
        if (inherit) {
            if (used + n + 1 > LIMIT)
                status = 206;
            else
                for (u32 i = 0; i <= n; ++i) block[used++] = p[i];
        } else if (*p != '=' && name < 256 && used + name + 2 < LIMIT) {
            u16 query[260];
            u16 *value = block + used + name + 1;
            query[0] = '%';
            for (u32 i = 0; i < name; ++i) block[used + i] = query[i + 1] = p[i];
            query[name + 1] = '%';
            query[name + 2] = 0;
            block[used + name] = '=';
            if (!WxeExpandProfileEnvironment(query, value, LIMIT - used - name - 1, 1)) {
                status = 206;
            } else {
                u32 i = 0;
                while (query[i] && query[i] == value[i]) ++i;
                if (query[i] || value[i]) { // Defined by the profile.
                    used += name + 1;
                    while (block[used]) ++used;
                    ++used;
                }
            }
        }
        p += n + 1;
    }
    FreeEnvironmentStringsW(source);
    if (status) {
        sid_free(block);
        return error(status);
    }
    block[used] = 0;
    block[used + 1] = 0;
    *out = block;
    return 1;
}
int WIN(DestroyEnvironmentBlock, 4) DestroyEnvironmentBlock(void *block) {
    if (!block)
        return error(87);
    sid_free(block);
    return 1;
}
