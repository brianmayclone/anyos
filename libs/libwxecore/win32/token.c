// SPDX-License-Identifier: MIT
// A query-only view of the current anyOS process identity. Token handles
// never grant a permission, and cannot be used to impersonate anyone.
#include "dispatcher.h"
#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#define sid_alloc malloc
#define sid_free free
static u32 WxeCurrentPrincipal(u32 *out) { return wxe_call(0x2aa, U(out), 0, 0, 0); }
#else
typedef uint8_t u8;
DISPATCH_IMPORT u32 WxeCurrentProcessQuery(uintptr_t);
DISPATCH_IMPORT u32 WxeCurrentPrincipal(u32 *);
DISPATCH_IMPORT u32 WxeLocalUserName(char *, u32);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *sid_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void sid_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif

extern int wxe_rpc_thread_identity(u32 *out);
extern void wxe_rpc_revert(void);

typedef struct {
    u32 *sid;
    u32 attributes;
} SidAttributes;
typedef struct {
    uintptr_t handle;
    u32 principal, rights, type, level;
} Token;

enum { MAX_TOKENS = 32 };
static Token tokens[MAX_TOKENS];
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

// Copy the token while it is live. A concurrent CloseHandle can then
// release the slot without altering the identity seen by this caller.
static int lookup(uintptr_t handle, Token *out) {
    enter();
    *out = tokens[handle % MAX_TOKENS];
    leave();
    return handle && out->handle == handle;
}
static int error(u32 code) {
    SetLastError(code);
    return 0;
}

// WXE has no Windows Credential Manager store. A valid local session has
// no entries. Do not query another OS, anyOS keyrings or user files.
static int empty_credentials(const void *filter, u32 flags, u32 *count, void ***entries) {
    if (!count || !entries)
        return error(87);
    *count = 0;
    *entries = NULL;
    if (flags > 1 || (flags && filter))
        return error(1004); // ERROR_INVALID_FLAGS
    u32 identity;
    if (!WxeCurrentPrincipal(&identity))
        return error(1312); // ERROR_NO_SUCH_LOGON_SESSION
    return error(1168); // ERROR_NOT_FOUND
}
int WIN(CredEnumerateW, 16) CredEnumerateW(const u16 *filter, u32 flags, u32 *count, void ***entries) {
    return empty_credentials(filter, flags, count, entries);
}
int WIN(CredEnumerateA, 16) CredEnumerateA(const char *filter, u32 flags, u32 *count, void ***entries) {
    return empty_credentials(filter, flags, count, entries);
}

static int allocate(u32 identity, u32 rights, u32 type, u32 level, uintptr_t *out) {
    enter();
    for (unsigned i = 0; i < MAX_TOKENS; i++) {
        uintptr_t handle = DISPATCH_TOKEN | (generation++ & DISPATCH_ID_MASK);
        unsigned idx = handle % MAX_TOKENS;
        if (tokens[idx].handle)
            continue;
        tokens[idx].principal = identity;
        tokens[idx].rights = rights;
        tokens[idx].type = type;
        tokens[idx].level = level;
        tokens[idx].handle = handle;
        leave();
        *out = handle;
        return 1;
    }
    leave();
    return error(4);
}
int WIN(OpenProcessToken, 12) OpenProcessToken(uintptr_t process, u32 rights, uintptr_t *out) {
    if (!out)
        return error(87);
    *out = 0;
#ifdef _M_IX86
    if (process != UINTPTR_MAX && !wxe_call(0x2dd, process, 1, 0, 0))
        return 0;
#else
    if (process != UINTPTR_MAX && !WxeCurrentProcessQuery(process))
        return 0;
#endif
    if (!(rights & 10) || (rights & ~0x2000au))
        return error(5);
    u32 identity;
    if (!WxeCurrentPrincipal(&identity))
        return error(5);
    return allocate(identity, rights, 1, 0, out);
}
// Both levels describe the local caller for SID and membership queries.
// No duplicate carries TOKEN_IMPERSONATE, TOKEN_DUPLICATE or delegation.
int WIN(DuplicateToken, 12) DuplicateToken(uintptr_t handle, u32 level, uintptr_t *out) {
    if (!out || level > 3)
        return error(87);
    *out = 0;
    Token token;
    if (!lookup(handle, &token))
        return error(6);
    if (!(token.rights & 2))
        return error(5);
    if ((level != 1 && level != 2) || (token.type == 2 && level > token.level))
        return error(1346);
    u32 current;
    if (!WxeCurrentPrincipal(&current) || current != token.principal)
        return error(5);
    return allocate(current, 8, 2, level, out);
}
int close_token(uintptr_t handle) {
    unsigned idx = handle % MAX_TOKENS;
    enter();
    int valid = handle && tokens[idx].handle == handle;
    if (valid)
        tokens[idx].handle = 0;
    leave();
    return valid ? 1 : error(6);
}

// Do not attribute the current desktop to a different RPC identity.
static int desktop_member(u32 principal) {
    u32 current;
    if (!WxeCurrentPrincipal(&current) || current != principal)
        return 0;
#ifdef _M_IX86
    return wxe_call(0x2ab, 0, 0x80000101u, 0, 0) == 1;
#else
    return WxeLocalUserName(NULL, 0x80000101u) == 1;
#endif
}

static void sid(u32 *out, u8 authority, u32 kind, u32 number) {
    out[0] = 0x201;
    out[1] = (u32)authority << 24;
    out[2] = kind;
    out[3] = number;
}
typedef struct {
    u16 length, maximum;
    u16 *buffer;
} TokenString;

u32 WIN(RtlFormatCurrentUserKeyPath, 4) RtlFormatCurrentUserKeyPath(TokenString *path) {
    if (!path) return 0xc000000d;
    *path = (TokenString){0};
    u32 identity;
    if (!wxe_rpc_thread_identity(&identity) && !WxeCurrentPrincipal(&identity))
        return 0xc0000022;
    // Match TokenUser's local S-1-22-1-uid identity, including UID zero.
    static const u16 prefix[] = L"\\Registry\\User\\S-1-22-1-";
    u16 reversed[5];
    unsigned count = 0, uid = identity & 65535;
    do {
        reversed[count++] = '0' + uid % 10;
        uid /= 10;
    } while (uid);
    u16 *buffer = sid_alloc(sizeof prefix + 2 * count);
    if (!buffer) return 0xc0000017;
    unsigned n = 0;
    while (prefix[n]) {
        buffer[n] = prefix[n];
        ++n;
    }
    while (count) buffer[n++] = reversed[--count];
    buffer[n] = 0;
    path->length = 2 * n;
    path->maximum = path->length + 2;
    path->buffer = buffer;
    return 0;
}

void WIN(RtlFreeUnicodeString, 4) RtlFreeUnicodeString(TokenString *path) {
    if (!path) return;
    if (path->buffer) sid_free(path->buffer);
    *path = (TokenString){0};
}

int WIN(GetTokenInformation, 20) GetTokenInformation(uintptr_t h, u32 kind, u32 *out, u32 cap, u32 *length) {
    if (!length)
        return error(87);
    u32 value, type, level = 1;
    if ((h == (uintptr_t)-5 || h == (uintptr_t)-6) && wxe_rpc_thread_identity(&value)) {
        type = 2;
    } else if (h == (uintptr_t)-5) {
        return error(1008);
    } else if (h == (uintptr_t)-4 || h == (uintptr_t)-6) {
        // Process and effective-token pseudo-handles are query-only.
        if (!WxeCurrentPrincipal(&value))
            return error(5);
        type = 1;
    } else {
        Token token;
        if (!lookup(h, &token))
            return error(6);
        if (!(token.rights & 8))
            return error(5);
        value = token.principal;
        type = token.type;
        level = token.level;
    }
    u32 uid = value & 65535, gid = value >> 16;
    int authenticated = kind == 2 && desktop_member(value);
    u32 groups = (uid == 0 ? 3 : 2) + authenticated;
    switch (kind) {
    case 1:
        *length = sizeof(SidAttributes) + 16;
        break; // TOKEN_USER
    case 2:
        // Group count aligned to the first pointer, then SID_AND_ATTRIBUTES
        // records, then 16 bytes per SID except Everyone and AU (12 each).
        *length = sizeof(uintptr_t) + groups * (sizeof(SidAttributes) + 16) - 4 * (1 + authenticated);
        break;
    case 4:
    case 5:
        *length = sizeof(uintptr_t) + 16;
        break;
    case 25: // TokenIntegrityLevel, label followed by S-1-16-RID
        *length = sizeof(SidAttributes) + 12;
        break;
    case 9:
        if (type != 2)
            return error(87);
        *length = 4;
        break;
    case 3:
    case 8:
    case 18:
    case 20:
    case 29:
        *length = 4;
        break;
    default:
        return error(50);
    }
    if (!out || cap < *length)
        return error(122);
    // Zero ABI padding as well as all returned fields.
    for (u32 i = 0; i < *length / sizeof(*out); ++i)
        out[i] = 0;
    SidAttributes *entry = (SidAttributes *)out;
    u32 *single = (u32 *)(entry + 1);
    switch (kind) {
    case 1:
        entry->sid = single;
        sid(single, 22, 1, uid);
        break;
    case 2: {
        out[0] = groups;
        SidAttributes *records = (SidAttributes *)((uintptr_t *)out + 1);
        u32 *ids = (u32 *)(records + groups);
        records[0] = (SidAttributes){ids, 7};
        sid(ids, 22, 2, gid);
        if (!uid) {
            records[1] = (SidAttributes){ids + 4, 7};
            sid(ids + 4, 5, 32, 544);
        }
        u32 *everyone = ids + 4 * (groups - 1 - authenticated);
        if (authenticated) {
            records[groups - 2] = (SidAttributes){everyone, 7};
            everyone[0] = 0x101;
            everyone[1] = 5u << 24;
            everyone[2] = 11;
            everyone += 3;
        }
        records[groups - 1] = (SidAttributes){everyone, 7};
        everyone[0] = 0x101;
        everyone[1] = 1u << 24;
        everyone[2] = 0;
        break;
    }
    case 4:
    case 5: {
        u32 *id = (u32 *)((uintptr_t *)out + 1);
        *(uintptr_t *)out = (uintptr_t)id;
        sid(id, 22, kind == 4 ? 1 : 2, kind == 4 ? uid : gid);
        break;
    }
    case 8:
        out[0] = type;
        break;
    case 9:
        out[0] = level;
        break;
    case 18:
        out[0] = 1;
        break; // TokenElevationTypeDefault
    case 25:
        // Report the level of the existing principal. Never claim the
        // Windows service identity or change any underlying permissions.
        entry->sid = single;
        entry->attributes = 0x60; // SE_GROUP_INTEGRITY | SE_GROUP_INTEGRITY_ENABLED
        single[0] = 0x101;
        single[1] = 16u << 24;
        single[2] = uid == 0 ? 0x3000 : 0x2000;
        break;
    case 20:
        out[0] = uid == 0;
        break;
    default:
        out[0] = 0;
        break; // no NT privileges or AppContainer
    }
    return 1;
}
int WIN(AllocateAndInitializeSid, 44)
    AllocateAndInitializeSid(const u8 *authority, u8 count, u32 a, u32 b, u32 c, u32 d, u32 e, u32 f, u32 g,
                             u32 h, u8 **result) {
    if (!result || !authority || count > 8)
        return error(87);
    const u32 subs[] = {a, b, c, d, e, f, g, h};
    u8 *s = sid_alloc(8 + 4 * count);
    if (!s)
        return error(8);
    s[0] = 1;
    s[1] = count;
    for (unsigned i = 0; i < 6; i++)
        s[2 + i] = authority[i];
    for (unsigned i = 0; i < count; i++)
        ((u32 *)s)[2 + i] = subs[i];
    *result = s;
    return 1;
}
int WIN(EqualSid, 8) EqualSid(const u8 *a, const u8 *b) {
    if (!a || !b || a[0] != 1 || a[1] > 15 || a[1] != b[1])
        return 0;
    for (unsigned i = 0; i < 8u + 4u * a[1]; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}
WIN(FreeSid, 4) void *FreeSid(void *s) {
    if (s)
        sid_free(s);
    return NULL;
}

// An authenticated local RPC call can expose a query-only thread token
// while its handler is acting for the identical caller uid and gid.
int WIN(OpenThreadToken, 16) OpenThreadToken(uintptr_t thread, u32 access, int self, uintptr_t *out) {
    (void)self;
    if (!out)
        return error(87);
    *out = 0;
    if (thread != UINTPTR_MAX - 1)
        return error(6);
    u32 identity;
    if (!wxe_rpc_thread_identity(&identity))
        return error(1008);
    if (!(access & 10) || (access & ~0x2000au))
        return error(5);
    return allocate(identity, access, 2, 1, out);
}
int WIN(RevertToSelf, 0) RevertToSelf(void) {
    wxe_rpc_revert();
    u32 identity;
    return WxeCurrentPrincipal(&identity) ? 1 : error(5);
}
int WIN(IsValidSid, 4) IsValidSid(const u8 *s) { return s && s[0] == 1 && s[1] <= 15; }
u32 WIN(GetLengthSid, 4) GetLengthSid(const u8 *s) { return IsValidSid(s) ? 8 + 4 * s[1] : error(1337); }
WIN(GetSidSubAuthorityCount, 4) u8 *GetSidSubAuthorityCount(u8 *s) {
    if (!IsValidSid(s)) {
        error(1337);
        return NULL;
    }
    return s + 1;
}
WIN(GetSidSubAuthority, 8) u32 *GetSidSubAuthority(u8 *s, u32 index) {
    if (!IsValidSid(s) || index >= s[1]) {
        error(87);
        return NULL;
    }
    return (u32 *)(s + 8 + 4 * index);
}
int WIN(CopySid, 12) CopySid(u32 cap, u8 *out, const u8 *src) {
    u32 n = GetLengthSid(src);
    if (!n)
        return 0;
    if (!out || cap < n)
        return error(122);
    for (u32 i = 0; i < n; i++)
        out[i] = src[i];
    return 1;
}

// Construct the absolute NT SIDs that do not require a domain. Creating
// a well-known identifier does not give the process membership in it.
int WIN(CreateWellKnownSid, 16) CreateWellKnownSid(u32 kind, const u8 *domain, u32 *out, u32 *cap) {
    if (!cap || domain)
        return error(87);
    u32 tmp[4] = {0};
    static const u8 nt[] = {1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14};
    static const u16 aliases[] = {544, 545, 546, 547, 548, 549, 550, 551, 552, 554, 555, 556};
    if (kind < 3)
        sid(tmp, kind, 0, 0);
    else if (kind <= 6)
        sid(tmp, 3, kind - 3, 0);
    else if (kind == 7)
        sid(tmp, 5, 0, 0);
    else if (kind <= 20)
        sid(tmp, 5, nt[kind - 8], 0);
    else if (kind >= 22 && kind <= 24)
        sid(tmp, 5, kind - 4, 0);
    else if (kind == 25)
        sid(tmp, 5, 32, 0);
    else if (kind >= 26 && kind <= 37)
        sid(tmp, 5, 32, aliases[kind - 26]);
    else
        return error(87);
    if (kind < 26)
        tmp[0] = kind == 7 ? 1 : 0x101;
    u32 size = GetLengthSid((const u8 *)tmp), available = *cap;
    *cap = size;
    return CopySid(available, (u8 *)out, (const u8 *)tmp);
}

// Classify a SID by its bytes alone. This is independent of the current
// principal and does not consult or alter token membership.
int WIN(IsWellKnownSid, 8) IsWellKnownSid(const u8 *value, u32 kind) {
    u32 expected[4], bytes = sizeof expected;
    return IsValidSid(value) && CreateWellKnownSid(kind, NULL, expected, &bytes) &&
           EqualSid(value, (const u8 *)expected);
}

int WIN(CheckTokenMembership, 12) CheckTokenMembership(uintptr_t h, const u8 *group, int *member) {
    if (!member)
        return error(87);
    *member = 0;
    if (!IsValidSid(group))
        return error(1337);
    u32 identity;
    if (!h) {
        if (!WxeCurrentPrincipal(&identity))
            return error(5);
    } else {
        Token token;
        if (!lookup(h, &token))
            return error(6);
        if (token.type != 2 || !(token.rights & 8))
            return error(1349);
        identity = token.principal;
    }
    u32 tmp[4];
    sid(tmp, 22, 2, identity >> 16);
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 22, 1, identity & 65535);
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 5, 32, 544);
    if (!(identity & 65535) && EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 5, 11, 0);
    tmp[0] = 0x101;
    if (EqualSid(group, (const u8 *)tmp) && desktop_member(identity))
        *member = 1;
    sid(tmp, 1, 0, 0);
    tmp[0] = 0x101;
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    return 1;
}

#ifdef _M_IX86
#include "../identity.h"

// Resolve only identities that WXE can establish locally. Reporting a
// well-known SID's name does not make the caller a member of that group.
int WIN(LookupAccountSidW, 28)
LookupAccountSidW(const u16 *system, const u8 *id, u16 *name, u32 *name_len,
                  u16 *domain, u32 *domain_len, u32 *use) {
    if (!name_len || !domain_len || !use)
        return error(87);
    if (!id || id[0] != 1 || id[1] > 15)
        return error(1337);
    if (system && *system && !(system[0] == '.' && !system[1]))
        return error(50);
    u32 identity, local[4];
    if (!WxeCurrentPrincipal(&identity))
        return error(5);
    sid(local, 22, 1, identity & 65535);
    const u16 *account = NULL, *authority = NULL;
    u16 user[257], host[257];
    u32 type;
    if (EqualSid(id, (const u8 *)local)) {
        u32 n = 257, m = 257;
        if (!GetUserNameW(user, &n) || !GetComputerNameW(host, &m))
            return 0;
        account = user;
        authority = host;
        type = 1; // SidTypeUser
    } else {
        static const struct {
            u32 sid[4];
            const u16 *account, *authority;
            u32 type;
        } names[] = {
            {{0x101, 1u << 24, 0, 0}, L"Everyone", L"", 5},
            {{0x101, 5u << 24, 18, 0}, L"SYSTEM", L"NT AUTHORITY", 5},
            {{0x201, 5u << 24, 32, 544}, L"Administrators", L"BUILTIN", 4},
            {{0x201, 5u << 24, 32, 545}, L"Users", L"BUILTIN", 4},
        };
        for (u32 i = 0; i < sizeof names / sizeof names[0]; ++i) {
            if (EqualSid(id, (const u8 *)names[i].sid)) {
                account = names[i].account;
                authority = names[i].authority;
                type = names[i].type;
                break;
            }
        }
        if (!account)
            return error(1332); // ERROR_NONE_MAPPED
    }
    u32 n = 0, m = 0;
    while (account[n])
        ++n;
    while (authority[m])
        ++m;
    if (!name || !domain || *name_len <= n || *domain_len <= m) {
        *name_len = n + 1;
        *domain_len = m + 1;
        return error(122);
    }
    for (u32 i = 0; i <= n; ++i)
        name[i] = account[i];
    for (u32 i = 0; i <= m; ++i)
        domain[i] = authority[i];
    *name_len = n;
    *domain_len = m;
    *use = type;
    return 1;
}
#endif

// Binary SID, ACL and security descriptor builders for both Windows ABIs.
// All data belongs to the caller. These APIs never modify anyOS permissions.
u32 WIN(GetSidLengthRequired, 4) GetSidLengthRequired(u8 count) {
    return 8u + 4u * count;
}
int WIN(InitializeSid, 12) InitializeSid(u8 *sid, const u8 *authority, u8 count) {
    if (!sid || !authority || count > 15) return error(87);
    sid[0] = 1;
    sid[1] = count;
    for (unsigned i = 0; i < 6; ++i) sid[i + 2] = authority[i];
    for (unsigned i = 0; i < count * 4u; ++i) sid[8 + i] = 0;
    return 1;
}

typedef struct {
    u8 revision, reserved;
    u16 bytes, count, padding;
} WxeAcl;

static u8 *acl_position(WxeAcl *acl, u32 index) {
    if (!acl || acl->revision < 2 || acl->revision > 4 ||
        acl->bytes < sizeof *acl || index > acl->count) return NULL;
    u32 pos = sizeof *acl;
    for (u32 i = 0; i < acl->count; ++i) {
        if (pos + 4 > acl->bytes) return NULL;
        u8 *ace = (u8 *)acl + pos;
        u32 length = ace[2] | ((u32)ace[3] << 8);
        if (length < 4 || (length & 3) || length > acl->bytes - pos) return NULL;
        if (i == index) return ace;
        pos += length;
    }
    return (u8 *)acl + pos;
}

int WIN(InitializeAcl, 12) InitializeAcl(WxeAcl *acl, u32 bytes, u32 revision) {
    if (!acl || bytes < sizeof *acl || bytes > 65535) return error(87);
    if (revision < 2 || revision > 4) return error(1306);
    *acl = (WxeAcl){(u8)revision, 0, (u16)(bytes & ~3u), 0, 0};
    return 1;
}
int WIN(GetAclInformation, 16)
GetAclInformation(WxeAcl *acl, u32 *out, u32 bytes, u32 kind) {
    u8 *end = acl ? acl_position(acl, acl->count) : NULL;
    if (!end) return error(1336);
    if (!out || (kind != 1 && kind != 2)) return error(87);
    if (bytes < (kind == 1 ? 4u : 12u)) return error(122);
    if (kind == 1) {
        out[0] = acl->revision;
    } else {
        out[0] = acl->count;
        out[1] = (u32)(end - (u8 *)acl);
        out[2] = acl->bytes - out[1];
    }
    return 1;
}

// Ordinary SID-based allow, deny, audit and alarm entries only. Validate
// the complete list before modifying the caller's ACL, including on alias.
int WIN(AddAce, 20)
AddAce(WxeAcl *acl, u32 revision, u32 index, const u8 *list, u32 bytes) {
    u8 *end = acl ? acl_position(acl, acl->count) : NULL;
    if (!end || !list || !bytes || (revision != 2 && revision != 4)) return error(87);
    if (bytes > acl->bytes - (size_t)(end - (u8 *)acl)) return error(122);
    u32 count = 0;
    for (u32 pos = 0; pos < bytes; ++count) {
        const u8 *ace = list + pos;
        if (bytes - pos < 16 || ace[0] > 3) return error(87);
        u32 length = ace[2] | ((u32)ace[3] << 8);
        if (length > bytes - pos || !IsValidSid(ace + 8) ||
            length != 8 + GetLengthSid(ace + 8)) return error(87);
        pos += length;
    }
    u8 *dst = index >= acl->count ? end : acl_position(acl, index);
    u8 *copy = sid_alloc(bytes);
    if (!copy) return error(8);
    for (u32 i = 0; i < bytes; ++i) copy[i] = list[i];
    while (end > dst) {
        --end;
        end[bytes] = *end;
    }
    for (u32 i = 0; i < bytes; ++i) dst[i] = copy[i];
    sid_free(copy);
    acl->count += count;
    if (revision > acl->revision) acl->revision = (u8)revision;
    return 1;
}
int WIN(AddAccessAllowedAce, 16)
AddAccessAllowedAce(WxeAcl *acl, u32 revision, u32 mask, const u8 *sid) {
    if (!IsValidSid(sid)) return error(1337);
    if (revision < 2 || revision > 4) return error(1306);
    u8 *ace = acl ? acl_position(acl, acl->count) : NULL;
    if (!ace) return error(1336);
    u32 size = 8 + GetLengthSid(sid);
    if (size > acl->bytes - (size_t)(ace - (u8 *)acl)) return error(1344);
    ace[0] = ace[1] = ace[3] = 0;
    ace[2] = (u8)size;
    for (unsigned i = 0; i < 4; ++i) ace[4+i] = (u8)(mask >> (i*8));
    for (unsigned i = 8; i < size; ++i) ace[i] = sid[i-8];
    if (revision > acl->revision) acl->revision = (u8)revision;
    ++acl->count;
    return 1;
}
typedef struct {
    u32 permissions, mode, inheritance;
    void *multiple;
    u32 operation, form, type;
    const u8 *sid;
} ExplicitAccess;
_Static_assert(sizeof(ExplicitAccess) == (sizeof(void *) == 4 ? 32 : 48), "EXPLICIT_ACCESS_W");

// Construct a new discretionary ACL in caller memory. No principal lookup
// or mutation of native file permissions takes place here.
u32 WIN(SetEntriesInAclW, 16)
SetEntriesInAclW(u32 count, const ExplicitAccess *entries, const WxeAcl *old, WxeAcl **result) {
    if (!result) return 87;
    *result = NULL;
    if (old) return 50; // Merging with an existing ACL is not implemented.
    if (!entries || !count || count > (65535 - sizeof(WxeAcl)) / 16) return 87;
    u32 bytes = sizeof(WxeAcl);
    for (u32 i = 0; i < count; ++i) {
        const ExplicitAccess *e = &entries[i];
        if (e->multiple || e->operation || e->form || e->mode < 1 || e->mode > 3)
            return 50;
        if (e->inheritance & ~0x1fu) return 87;
        if (!IsValidSid(e->sid)) return 1337;
        bytes += 8 + GetLengthSid(e->sid);
        if (bytes > 65535) return 1344;
    }
    WxeAcl *acl = sid_alloc(bytes);
    if (!acl) return 8;
    if (!InitializeAcl(acl, bytes, 2)) {
        sid_free(acl);
        return 87;
    }
    // Deny entries precede grants. Preserve input order within each group.
    for (int deny = 1; deny >= 0; --deny) {
        for (u32 i = 0; i < count; ++i) {
            const ExplicitAccess *e = &entries[i];
            if ((e->mode == 3) != deny) continue;
            u8 *ace = acl_position(acl, acl->count);
            if (!ace || !AddAccessAllowedAce(acl, 2, e->permissions, e->sid)) {
                sid_free(acl);
                return 1336;
            }
            ace[0] = (u8)deny;
            ace[1] = (u8)e->inheritance;
        }
    }
    *result = acl;
    return 0;
}

int WIN(GetAce, 12) GetAce(WxeAcl *acl, u32 index, void **out) {
    if (!out || !acl || index >= acl->count) return error(87);
    u8 *ace = acl_position(acl, index);
    if (!ace) return error(1336);
    *out = ace;
    return 1;
}

typedef struct {
    u8 revision, reserved;
    u16 control;
    u8 *owner, *group;
    WxeAcl *sacl, *dacl;
} WxeDescriptor;
_Static_assert(sizeof(WxeDescriptor) == (sizeof(void *) == 4 ? 20 : 40) && sizeof(WxeAcl) == 8,
               "Windows security layout");

#ifdef _M_IX86
// Translate only inheritable allow entries with an exact native mapping.
// Root represents Administrators and LocalSystem. A grant to Users is
// redundant only when Everyone already has the same access.
static int root_owner(const u8 *owner) {
    u32 tmp[4];
    sid(tmp, 22, 1, 0); // WXE token for UID 0
    if (EqualSid(owner, (const u8 *)tmp)) return 1;
    sid(tmp, 5, 32, 544); // BUILTIN\Administrators
    if (EqualSid(owner, (const u8 *)tmp)) return 1;
    sid(tmp, 5, 18, 0); // LocalSystem
    tmp[0] = 0x101;
    return EqualSid(owner, (const u8 *)tmp);
}

u32 wxe_directory_mode(const WxeDescriptor *d, u32 *mode) {
    if (!d || d->revision != 1 || d->group || d->sacl ||
        (d->control != 4 && d->control != 12) || !d->dacl)
        return 50;
    if (d->owner && !root_owner(d->owner)) return 50;
    WxeAcl *acl = d->dacl;
    if (!acl_position(acl, acl->count)) return 1336;
    unsigned admins = 0, system = 0, everyone = 0, users = 0;
    const u8 *ace = (const u8 *)(acl + 1);
    for (u32 i = 0; i < acl->count; ++i) {
        u32 length = ace[2] | ((u32)ace[3] << 8);
        if (ace[0] != 0 || ace[1] != 3 || (length != 20 && length != 24))
            return 50;
        const u32 *words = (const u32 *)ace;
        if (length == 24 && words[2] == 0x201 && words[3] == 0x05000000 && words[4] == 32) {
            if (words[5] == 544 && words[1] == 0x001f01ff) admins = 1;
            else if (words[5] == 545 && words[1] == 0xa0000000) users = 1;
            else return 50;
        } else if (length == 20 && words[2] == 0x101 && words[3] == 0x05000000 &&
                   words[4] == 18 && words[1] == 0x001f01ff) {
            system = 1;
        } else if (length == 20 && words[2] == 0x101 && words[3] == 0x01000000 &&
                   !words[4] && words[1] == 0xa0000000) {
            everyone = 1;
        } else return 50;
        ace += length;
    }
    if (!admins || !system || (users && !everyone)) return 50;
    *mode = everyone ? 0xf11 : 0xf00;
    return 0;
}
#endif

int WIN(InitializeSecurityDescriptor, 8)
InitializeSecurityDescriptor(WxeDescriptor *d, u32 revision) {
    if (!d) return error(87);
    if (revision != 1) return error(1305);
    *d = (WxeDescriptor){.revision = 1};
    return 1;
}
int WIN(GetSecurityDescriptorControl, 12)
GetSecurityDescriptorControl(const WxeDescriptor *d, u16 *control, u32 *revision) {
    if (!d || !control || !revision) return error(87);
    *revision = d->revision;
    if (d->revision != 1) return error(1305);
    *control = d->control;
    return 1;
}
static int absolute_sd(WxeDescriptor *d) {
    return d && d->revision == 1 && !(d->control & 0x8000);
}
int WIN(SetSecurityDescriptorDacl, 16)
SetSecurityDescriptorDacl(WxeDescriptor *d, int present, WxeAcl *acl, int inferred) {
    if (!absolute_sd(d)) return error(1338);
    if (present && acl && !acl_position(acl, acl->count)) return error(1336);
    d->dacl = present ? acl : NULL;
    d->control = (d->control & ~12u) | (present ? (inferred ? 12 : 4) : 0);
    return 1;
}
int WIN(SetSecurityDescriptorOwner, 12)
SetSecurityDescriptorOwner(WxeDescriptor *d, u8 *sid, int inferred) {
    if (!absolute_sd(d)) return error(1338);
    if (sid && !IsValidSid(sid)) return error(1337);
    d->owner = sid;
    d->control = (d->control & ~1u) | !!inferred;
    return 1;
}
int WIN(SetSecurityDescriptorGroup, 12)
SetSecurityDescriptorGroup(WxeDescriptor *d, u8 *sid, int inferred) {
    if (!absolute_sd(d)) return error(1338);
    if (sid && !IsValidSid(sid)) return error(1337);
    d->group = sid;
    d->control = (d->control & ~2u) | (inferred ? 2 : 0);
    return 1;
}
int WIN(MakeSelfRelativeSD, 12)
MakeSelfRelativeSD(WxeDescriptor *d, u32 *out, u32 *size) {
    if (!size || !absolute_sd(d)) return error(87);
    const u8 *fields[] = {d->owner, d->group, (d->control & 16) ? (u8 *)d->sacl : NULL,
                          (d->control & 4) ? (u8 *)d->dacl : NULL};
    u32 lengths[4] = {0};
    u32 need = 20;
    for (unsigned i = 0; i < 4; ++i) {
        if (!fields[i]) continue;
        if (i < 2) {
            lengths[i] = GetLengthSid(fields[i]);
            if (!lengths[i]) return 0;
        } else {
            WxeAcl *a = (WxeAcl *)fields[i];
            if (!acl_position(a, a->count) || (a->bytes & 3)) return error(1336);
            lengths[i] = a->bytes;
        }
        need += lengths[i];
    }
    u32 cap = *size;
    *size = need;
    if (!out || cap < need) return error(122);
    out[0] = 1u | ((u32)(d->control | 0x8000u) << 16);
    u32 pos = 20;
    for (unsigned i = 0; i < 4; ++i) {
        out[1+i] = lengths[i] ? pos : 0;
        for (u32 j = 0; j < lengths[i]; ++j) ((u8 *)out)[pos++] = fields[i][j];
    }
    return 1;
}

#ifndef _M_IX86
void WIN(BuildExplicitAccessWithNameW, 20)
BuildExplicitAccessWithNameW(ExplicitAccess *e, const u16 *name, u32 permissions, u32 mode, u32 inheritance) {
    if (e)
        *e = (ExplicitAccess){.permissions = permissions, .mode = mode, .inheritance = inheritance,
                              .form = 1, .sid = (const u8 *)name};
}

static int current_user_name(const u16 *name) {
    static const char key[] = "CURRENT_USER";
    if (!name) return 0;
    for (unsigned i = 0; i < sizeof key; ++i) {
        u16 c = name[i];
        if (c >= 'a' && c <= 'z') c -= 32;
        if (c != key[i]) return 0;
    }
    return 1;
}

// Construct a new DACL with the existing ACL builder. Unsupported trustees,
// merging, ownership changes and audit rules must never become null grants.
u32 WIN(BuildSecurityDescriptorW, 36)
BuildSecurityDescriptorW(const void *owner, const void *group, u32 count, const ExplicitAccess *entries,
                         u32 audits, const void *audit, const void *old, u32 *size, void **result) {
    if (!size || !result) return 87;
    *size = 0;
    *result = NULL;
    if (owner || group || old || audits || audit) return 50;
    if (!entries || !count || count > 256) return 87;
    ExplicitAccess *copy = sid_alloc(count * sizeof(*copy));
    if (!copy) return 8;
    u32 identity, user[4], status = 0;
    for (u32 i = 0; i < count; ++i) {
        copy[i] = entries[i];
        if (copy[i].form != 1) continue;
        if (!current_user_name((const u16 *)copy[i].sid)) {
            status = 1332; // ERROR_NONE_MAPPED
            break;
        }
        if (!wxe_rpc_thread_identity(&identity) && !WxeCurrentPrincipal(&identity)) {
            status = 5;
            break;
        }
        sid(user, 22, 1, identity & 65535);
        copy[i].form = 0;
        copy[i].sid = (const u8 *)user;
    }
    WxeAcl *acl = NULL;
    if (!status) status = SetEntriesInAclW(count, copy, NULL, &acl);
    sid_free(copy);
    if (status) return status;
    WxeDescriptor sd = {.revision = 1, .control = 4, .dacl = acl};
    u32 bytes = 20 + acl->bytes;
    u32 *relative = sid_alloc(bytes);
    if (!relative) status = 8;
    else if (!MakeSelfRelativeSD(&sd, relative, &bytes)) {
        sid_free(relative);
        status = 1338;
    } else {
        *size = bytes;
        *result = relative;
    }
    sid_free(acl);
    return status;
}
#endif

// Absolute descriptors have native pointers. A self-relative descriptor
// stores four 32-bit offsets even in Win64, and can share a SID.
static u32 descriptor_size(const WxeDescriptor *d, u32 limit) {
    if (!d || limit < 20 || d->revision != 1) return 0;
    int relative = !!(d->control & 0x8000);
    u32 length = relative ? 20 : sizeof(*d);
    for (unsigned i = 0; i < 4; ++i) {
        if ((i == 2 && !(d->control & 16)) || (i == 3 && !(d->control & 4))) continue;
        const u8 *field;
        u32 offset = length;
        if (relative) {
            offset = ((const u32 *)d)[1+i];
            if (!offset) continue;
            if (offset < 20 || (offset & 3) || offset > limit - 8) return 0;
            field = (const u8 *)d + offset;
        } else {
            field = i == 0 ? d->owner : i == 1 ? d->group :
                    i == 2 ? (const u8 *)d->sacl : (const u8 *)d->dacl;
            if (!field) continue;
        }
        u32 n;
        if (i < 2) {
            if (!IsValidSid(field)) return 0;
            n = GetLengthSid(field);
        } else {
            WxeAcl *acl = (WxeAcl *)field;
            if (acl->bytes > limit - offset || (acl->bytes & 3) || !acl_position(acl, acl->count)) return 0;
            n = acl->bytes;
        }
        if (n > limit - offset) return 0;
        if (offset + n > length) length = offset + n;
    }
    return length;
}
static u32 descriptor_length(const WxeDescriptor *d) {
    uintptr_t room = UINTPTR_MAX - (uintptr_t)d;
    return descriptor_size(d, room < UINT32_MAX ? (u32)room : UINT32_MAX);
}

// The offline registry reader passes a slice of the hive. Bound every
// offset and ACL walk by that slice before following any relative pointer.
u8 WIN(RtlValidRelativeSecurityDescriptor, 12)
RtlValidRelativeSecurityDescriptor(const u32 *data, u32 bytes, u32 required) {
    if (!data || bytes < 20 || !(data[0] & 0x80000000u) || (required & ~15u)) return 0;
    if ((required & 1) && !data[1]) return 0;
    if ((required & 2) && !data[2]) return 0;
    if ((required & 4) && !(data[0] & 0x40000)) return 0;
    if ((required & 8) && !(data[0] & 0x100000)) return 0;
    return descriptor_size((const WxeDescriptor *)data, bytes) != 0;
}

u32 WIN(GetSecurityDescriptorLength, 4) GetSecurityDescriptorLength(const WxeDescriptor *d) {
    return descriptor_length(d);
}
int WIN(IsValidSecurityDescriptor, 4) IsValidSecurityDescriptor(const WxeDescriptor *d) {
    return descriptor_length(d) != 0;
}

// A query returns a borrowed pointer into the descriptor or caller storage.
// An absent ACL is distinct from a present ACL with a null pointer.
static int sd_query(WxeDescriptor *d, unsigned field, int *present, void **out, int *inferred) {
    if (!out || !inferred || (field >= 2 && !present)) return error(87);
    if (!descriptor_length(d)) return error(1338);
    const u16 flags[] = {1, 2, 32, 8};
    if (present) {
        *present = !!(d->control & (flags[field] >> 1));
        if (!*present) return 1;
    }
    if (d->control & 0x8000) {
        u32 offset = ((u32 *)d)[field + 1];
        *out = offset ? (u8 *)d + offset : NULL;
    } else {
        void *members[] = {d->owner, d->group, d->sacl, d->dacl};
        *out = members[field];
    }
    *inferred = !!(d->control & flags[field]);
    return 1;
}

static void fill_owner(u32 *sd, u32 identity, u32 info, void **owner, void **group) {
    sd[0] = 0x80000001; // revision 1, self-relative
    sd[1] = sd[2] = sd[3] = sd[4] = 0;
    u32 *next = sd + 5;
    if (info & 1) {
        sd[1] = 20;
        sid(next, 22, 1, identity & 65535);
        if (owner) *owner = next;
        next += 4;
    }
    if (info & 2) {
        sd[2] = (u32)(next - sd) * 4;
        sid(next, 22, 2, identity >> 16);
        if (group) *group = next;
    }
}

static u32 describe_owner(u32 identity, u32 info, void **owner, void **group, void **descriptor) {
    u32 *sd = sid_alloc(20 + (info == 3 ? 32 : 16));
    if (!sd) return 8;
    fill_owner(sd, identity, info, owner, group);
    *descriptor = sd;
    return 0;
}

#ifdef _M_IX86
static u32 WxeNamedPrincipal(const u16 *name, u32 *identity) {
    return wxe_call(0x310, U(name), U(identity), 0, 0);
}
#else
DISPATCH_IMPORT u32 WxeNamedPrincipal(const u16 *, u32 *);
#endif

static u32 file_principal(const u16 *name, u32 *identity) {
    u32 caller, process;
    if (!WxeCurrentPrincipal(&process) ||
        (wxe_rpc_thread_identity(&caller) && caller != process)) return 5;
    return WxeNamedPrincipal(name, identity);
}

#ifdef _M_IX86
// File owners and groups are backed by the native stat result. The host
// has no matching Windows discretionary or auditing ACL for a file.
int WIN(GetFileSecurityW, 20) GetFileSecurityW(const u16 *name, u32 info,
        void *out, u32 capacity, u32 *needed) {
    if (!name || !needed || !info) return error(87);
    *needed = 0;
    if (info & ~3u) return error(50);
    u32 identity;
    u32 status = file_principal(name, &identity);
    if (status) return error(status);
    u32 bytes = info == 3 ? 52 : 36;
    *needed = bytes;
    if (capacity < bytes) return error(122);
    if (!out) return error(87);
    u32 sd[13];
    fill_owner(sd, identity, info, NULL, NULL);
    __builtin_memcpy(out, sd, bytes);
    return 1;
}

int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WIN(GetFileSecurityA, 20) GetFileSecurityA(const char *name, u32 info,
        void *out, u32 capacity, u32 *needed) {
    if (!name) return error(87);
    u16 path[1024];
    if (!MultiByteToWideChar(0, 0, name, -1, path, 1024)) return 0;
    return GetFileSecurityW(path, info, out, capacity, needed);
}
#else
u32 WIN(GetNamedSecurityInfoW, 32) GetNamedSecurityInfoW(const u16 *name, u32 type, u32 info,
        void **owner, void **group, void **dacl, void **sacl, void **descriptor) {
    if (descriptor) *descriptor = NULL;
    if (owner) *owner = NULL;
    if (group) *group = NULL;
    if (dacl) *dacl = NULL;
    if (sacl) *sacl = NULL;
    if (!name || !descriptor || !info) return 87;
    if (type != 1 || (info & ~3u)) return 50;
    u32 identity;
    u32 status = file_principal(name, &identity);
    if (status) return status;
    return describe_owner(identity, info, owner, group, descriptor);
}
#endif

// A pseudo-handle names the current process with full query access.
// Other handles require an object-specific READ_CONTROL check. Never
// substitute the caller's ownership or a null ACL for those objects.
u32 WIN(GetSecurityInfo, 32) GetSecurityInfo(uintptr_t object, u32 type, u32 info,
        void **owner, void **group, void **dacl, void **sacl, void **descriptor) {
    if (descriptor) *descriptor = NULL;
    if (owner) *owner = NULL;
    if (group) *group = NULL;
    if (dacl) *dacl = NULL;
    if (sacl) *sacl = NULL;
    if (!object) return 6;
    if (!descriptor || !info) return 87;
    if (type != 6 || object != UINTPTR_MAX || (info & ~3u)) return 50;
    u32 identity, caller;
    if (!WxeCurrentPrincipal(&identity) ||
        (wxe_rpc_thread_identity(&caller) && caller != identity)) return 5;

    return describe_owner(identity, info, owner, group, descriptor);
}

int WIN(GetSecurityDescriptorOwner, 12)
GetSecurityDescriptorOwner(WxeDescriptor *d, void **out, int *inferred) {
    return sd_query(d, 0, NULL, out, inferred);
}
int WIN(GetSecurityDescriptorGroup, 12)
GetSecurityDescriptorGroup(WxeDescriptor *d, void **out, int *inferred) {
    return sd_query(d, 1, NULL, out, inferred);
}
int WIN(GetSecurityDescriptorSacl, 16)
GetSecurityDescriptorSacl(WxeDescriptor *d, int *present, void **out, int *inferred) {
    return sd_query(d, 2, present, out, inferred);
}
int WIN(GetSecurityDescriptorDacl, 16)
GetSecurityDescriptorDacl(WxeDescriptor *d, int *present, void **out, int *inferred) {
    return sd_query(d, 3, present, out, inferred);
}
#ifndef _M_IX86
// In-memory, parent-based inheritance for private objects. No token is
// consulted and no permissions on native kernel objects are changed.
int WIN(CreatePrivateObjectSecurityWithMultipleInheritance, 36)
CreatePrivateObjectSecurityWithMultipleInheritance(
    const WxeDescriptor *parent, const WxeDescriptor *creator, u32 **out,
    const void *types, u32 count, int directory, u32 flags,
    uintptr_t token, const u32 *mapping) {
    if (!out) return error(87);
    *out = NULL;
    // Require caller-managed privilege/owner validation and parent defaults.
    if (creator || types || count || token || (flags & 0x78) != 0x78 ||
        (flags & ~0x107bu)) return error(50);
    if (!mapping || !descriptor_length(parent)) return error(1338);
    if ((parent->control & 16) || !(parent->control & 4)) return error(50);
    WxeDescriptor child = {1, 0, 4, NULL, NULL, NULL, NULL};
    WxeAcl *source;
    if (parent->control & 0x8000) {
        const u32 *rel = (const u32 *)parent;
        u8 *base = (u8 *)parent;
        if (!rel[1] || !rel[2] || !rel[4]) return error(50);
        child.owner = base + rel[1];
        child.group = base + rel[2];
        source = (WxeAcl *)(base + rel[4]);
    } else {
        child.owner = parent->owner;
        child.group = parent->group;
        source = parent->dacl;
        if (!child.owner || !child.group || !source) return error(50);
    }
    if (flags & 1) child.control |= 0x400;
    WxeAcl *acl = sid_alloc(source->bytes);
    if (!acl) return error(8);
    *acl = (WxeAcl){source->revision, 0, sizeof *acl, 0, 0};
    child.dacl = acl;
    const u8 *ace = (const u8 *)(source + 1);
    for (unsigned i = 0; i < source->count; ++i) {
        u32 n = ace[2] | ((u32)ace[3] << 8);
        u8 f = ace[1];
        int effective = f & (directory ? 2 : 1);
        int propagate = directory && (f & 3) && !(f & 4);
        if (effective || propagate) {
            // Support ordinary allow and deny entries for concrete SIDs.
            if (ace[0] > 1 || n < 16 || !IsValidSid(ace + 8) ||
                GetLengthSid(ace + 8) != n - 8 || ((const u32 *)ace)[3] == 0x03000000) {
                sid_free(acl);
                return error(50);
            }
            u8 *dst = (u8 *)acl + acl->bytes;
            for (unsigned j = 0; j < n; ++j) dst[j] = ace[j];
            dst[1] = (propagate ? f & 3 : 0) | (effective ? 0 : 8) | ((flags & 1) ? 16 : 0);
            u32 mask = ((const u32 *)ace)[1];
            for (unsigned j = 0; j < 4; ++j)
                if (mask & (0x80000000u >> j)) mask |= mapping[j];
            ((u32 *)dst)[1] = mask & 0x0fffffffu;
            acl->bytes += n;
            ++acl->count;
        }
        ace += n;
    }
    if (!acl->count) { sid_free(acl); return error(50); }
    u32 bytes = 20 + GetLengthSid(child.owner) + GetLengthSid(child.group) + acl->bytes;
    u32 *result = sid_alloc(bytes);
    int ok = result && MakeSelfRelativeSD(&child, result, &bytes);
    sid_free(acl);
    if (!result) return error(8);
    if (!ok) { sid_free(result); return 0; }
    *out = result;
    return 1;
}

int WIN(DestroyPrivateObjectSecurity, 4) DestroyPrivateObjectSecurity(void **object) {
    if (!object || !*object) return error(87);
    sid_free(*object);
    *object = NULL;
    return 1;
}
#endif

#ifndef _M_IX86
DISPATCH_IMPORT int WxeExpandProfileEnvironment(const u16 *, u16 *, u32, u32);
#endif

int WIN(ExpandEnvironmentStringsForUserW, 16)
    ExpandEnvironmentStringsForUserW(uintptr_t handle, const u16 *src, u16 *dst, u32 count) {
    if (!src || !dst)
        return error(87);
    if (handle) {
        Token token;
        if (!lookup(handle, &token))
            return error(6);
        // Existing WXE query handles intentionally lack TOKEN_IMPERSONATE.
        // Never substitute the caller's process environment for another user.
        u32 identity;
        if ((token.rights & 0x0e) != 0x0e || !WxeCurrentPrincipal(&identity) || token.principal != identity)
            return error(5);
    }
#ifdef _M_IX86
    return wxe_call(0x02d9, U(src), U(dst), count, handle != 0);
#else
    return WxeExpandProfileEnvironment(src, dst, count, handle != 0);
#endif
}

#ifndef _M_IX86
// WXE provisions one persistent local profile. Keep this path consistent
// with CSIDL_PROFILE and never map an unrelated token to the default user.
static const u16 local_profile[] = L"C:\\Users\\Default";
DISPATCH_IMPORT u32 GetFileAttributesW(const u16 *);
static int current_profile(void) {
    u32 identity;
    if (!WxeCurrentPrincipal(&identity))
        return error(5);
    u32 attrs = GetFileAttributesW(local_profile);
    return (attrs != UINT32_MAX && (attrs & 16)) ? 1 : error(2);
}
int WIN(GetProfileType, 4) GetProfileType(u32 *flags) {
    if (!flags)
        return error(87);
    if (!current_profile())
        return 0;
    *flags = 0; // No temporary, mandatory or roaming policy.
    return 1;
}
int WIN(GetUserProfileDirectoryW, 12) GetUserProfileDirectoryW(uintptr_t handle, u16 *dst, u32 *count) {
    Token token;
    if (!count)
        return error(87);
    if (!lookup(handle, &token))
        return error(6);
    u32 identity;
    if (!(token.rights & 8) || !WxeCurrentPrincipal(&identity) || token.principal != identity)
        return error(5);
    if (!current_profile())
        return 0;
    u32 capacity = *count;
    *count = sizeof(local_profile) / sizeof(*local_profile);
    if (!dst || capacity < *count)
        return error(122);
    for (u32 i = 0; i < sizeof(local_profile) / sizeof(*local_profile); ++i)
        dst[i] = local_profile[i];
    return 1;
}
#endif

int WIN(IsUserAnAdmin, 0) IsUserAnAdmin(void) {
    u32 admins[4];
    int member = 0;
    sid(admins, 5, 32, 544);
    return CheckTokenMembership(0, (const u8 *)admins, &member) && member;
}
