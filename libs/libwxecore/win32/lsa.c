// SPDX-License-Identifier: MIT
// Local Security Authority: names and SIDs of the accounts this system has.
// A policy handle only allows these lookups. There is no policy to read or
// change, and no other computer to ask.
#include "winrt.h"
#ifdef _WIN64
#define LSA_IMPORT __declspec(dllimport)
#else
#define LSA_IMPORT
#endif
LSA_IMPORT u32 __stdcall GetLastError(void);
u32 __stdcall RtlNtStatusToDosError(u32);
int __stdcall LookupAccountSidW(const u16 *, const u8 *, u16 *, u32 *, u16 *, u32 *, u32 *);
int __stdcall LookupAccountNameW(const u16 *, const u16 *, void *, u32 *, u16 *, u32 *, u32 *);
int __stdcall IsValidSid(const u8 *);

enum { BAD_HANDLE = 0xc0000008u, BAD_ARGUMENT = 0xc000000du, NO_MEMORY = 0xc0000017u, DENIED = 0xc0000022u,
       NONE_MAPPED = 0xc0000073u, SOME_NOT_MAPPED = 0x107u, UNSUPPORTED = 0xc00000bbu, UNKNOWN = 8, TEXT = 260, LIMIT = 1000 };
static const uintptr_t POLICY = 0x5afd0001; // nothing is kept for it
typedef struct { u16 length, capacity; u16 *text; } LsaString;
typedef struct { LsaString name; u8 *sid; } Domain;
typedef struct { u32 count; Domain *list; u32 capacity; } Domains;
typedef struct { u32 use; LsaString name; int domain; } Name;
typedef struct { u32 use; u8 *sid; int domain; u32 flags; } Sid;

u32 WIN(LsaOpenPolicy, 16) LsaOpenPolicy(const LsaString *system, const void *attributes, u32 access, uintptr_t *out) {
    if (!out || !attributes) return BAD_ARGUMENT;
    *out = 0;
    if (system && system->length && !(system->length == 2 && system->text[0] == '.')) return UNSUPPORTED;
    // POLICY_VIEW_LOCAL_INFORMATION, POLICY_LOOKUP_NAMES, READ_CONTROL,
    // MAXIMUM_ALLOWED, GENERIC_READ, GENERIC_EXECUTE
    if (access & ~0xa2020801u) return DENIED;
    *out = POLICY;
    return 0;
}
u32 WIN(LsaClose, 4) LsaClose(uintptr_t policy) { return policy == POLICY ? 0 : BAD_HANDLE; }
u32 WIN(LsaFreeMemory, 4) LsaFreeMemory(void *memory) {
    if (memory) free(memory);
    return 0;
}
u32 WIN(LsaNtStatusToWinError, 4) LsaNtStatusToWinError(u32 status) {
    return status == (u32)NONE_MAPPED ? 1332 : status == (u32)SOME_NOT_MAPPED ? 1301 : RtlNtStatusToDosError(status);
}

static u32 units(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static void put(LsaString *s, u16 *room, const u16 *text) {
    u32 n = units(text);
    __builtin_memcpy(room, text, (n + 1) * 2);
    *s = (LsaString){(u16)(n * 2), (u16)(n * 2 + 2), room};
}
// The list is one allocation: header, records, then a name and SID for each.
enum { DOMAIN_BYTES = TEXT * 2 + 72 };
static Domains *new_domains(u32 count) {
    Domains *d = malloc(sizeof *d + count * (sizeof(Domain) + DOMAIN_BYTES));
    if (d) *d = (Domains){0, (Domain *)(d + 1), count};
    return d;
}
// The domain of an account: its SID without the last number.
static int domain_of(Domains *d, const u16 *name, const u8 *sid) {
    u32 parts = sid[1] > 1 ? sid[1] - 1u : sid[1], size = 8 + 4 * parts;
    for (u32 i = 0; i < d->count; ++i) {
        const u8 *old = d->list[i].sid;
        if (old[1] == parts && !__builtin_memcmp(old + 2, sid + 2, size - 2)) return (int)i;
    }
    u8 *room = (u8 *)(d->list + d->capacity) + d->count * DOMAIN_BYTES;
    __builtin_memcpy(room, sid, size);
    room[1] = (u8)parts;
    d->list[d->count].sid = room;
    put(&d->list[d->count].name, (u16 *)(room + 72), name);
    return (int)d->count++;
}

u32 WIN(LsaLookupSids, 20)
LsaLookupSids(uintptr_t policy, u32 count, const u8 *const *sids, Domains **domains, Name **names) {
    if (domains) *domains = NULL;
    if (names) *names = NULL;
    if (policy != POLICY) return BAD_HANDLE;
    if (!count || count > LIMIT || !sids || !domains || !names) return BAD_ARGUMENT;
    for (u32 i = 0; i < count; ++i)
        if (!sids[i] || !IsValidSid(sids[i])) return BAD_ARGUMENT;
    Name *out = malloc(count * (sizeof *out + TEXT * 2));
    Domains *list = new_domains(count);
    if (!out || !list) {
        if (out) free(out);
        if (list) free(list);
        return NO_MEMORY;
    }
    u16 *room = (u16 *)(out + count);
    u32 mapped = 0;
    for (u32 i = 0; i < count; ++i, room += TEXT) {
        u16 account[TEXT], authority[TEXT];
        u32 n = TEXT, m = TEXT, use;
        account[0] = 0;
        int ok = LookupAccountSidW(NULL, sids[i], account, &n, authority, &m, &use);
        if (!ok) account[0] = 0;
        out[i].use = ok ? use : UNKNOWN;
        out[i].domain = ok ? domain_of(list, authority, sids[i]) : -1;
        put(&out[i].name, room, account);
        mapped += !!ok;
    }
    *domains = list;
    *names = out;
    return mapped == count ? 0 : mapped ? SOME_NOT_MAPPED : NONE_MAPPED;
}
u32 WIN(LsaLookupNames2, 24)
LsaLookupNames2(uintptr_t policy, u32 flags, u32 count, const LsaString *names, Domains **domains, Sid **sids) {
    enum { SID_BYTES = 68 };
    if (domains) *domains = NULL;
    if (sids) *sids = NULL;
    if (policy != POLICY) return BAD_HANDLE;
    if ((flags & ~0x80000000u) || !count || count > LIMIT || !names || !domains || !sids) return BAD_ARGUMENT;
    Sid *out = malloc(count * (sizeof *out + SID_BYTES));
    Domains *list = new_domains(count);
    if (!out || !list) {
        if (out) free(out);
        if (list) free(list);
        return NO_MEMORY;
    }
    u8 *room = (u8 *)(out + count);
    u32 mapped = 0;
    for (u32 i = 0; i < count; ++i, room += SID_BYTES) {
        u16 name[TEXT * 2], authority[TEXT];
        u32 n = names[i].length / 2, size = SID_BYTES, m = TEXT, use;
        int ok = n && n < TEXT * 2 && names[i].text;
        if (ok) {
            __builtin_memcpy(name, names[i].text, n * 2);
            name[n] = 0;
            ok = LookupAccountNameW(NULL, name, room, &size, authority, &m, &use);
        }
        out[i] = (Sid){ok ? use : UNKNOWN, ok ? room : NULL, ok ? domain_of(list, authority, room) : -1, 0};
        mapped += !!ok;
    }
    *domains = list;
    *sids = out;
    return mapped == count ? 0 : mapped ? SOME_NOT_MAPPED : NONE_MAPPED;
}
