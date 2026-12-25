// SPDX-License-Identifier: MIT
// A view of the current anyOS process identity. Token handles never grant a
// permission, and cannot be used to impersonate anyone else. They can only
// limit a thread or a new process, see restricted.h.
#include "dispatcher.h"
#include "window_station.h"
#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#define sid_alloc malloc
#define sid_free free
static u32 WxeCurrentPrincipal(u32 *out) { return wxe_call(0x2aa, U(out), 0, 0, 0); }
#else
typedef uint8_t u8;
DISPATCH_IMPORT u32 WxeCurrentPrincipal(u32 *);
DISPATCH_IMPORT u32 WxeLocalUserName(char *, u32);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT u32 GetFileType(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
static void *sid_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void sid_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif

extern int wxe_rpc_thread_identity(u32 *out);
extern u32 wxe_rpc_thread_level(void);
extern void wxe_rpc_revert(void);
// TEB.IsImpersonating holds the impersonation level of this thread, or 0,
// and above it the session of the token.
enum { SESSION_SHIFT = 2 };
static volatile u32 *thread_level(void) {
#ifdef _M_IX86
    return (volatile u32 *)(teb() + 0xf9c);
#else
    unsigned char *block;
    __asm__("movq %%gs:0x30, %0" : "=r"(block));
    return (volatile u32 *)(block + 0x179c);
#endif
}
static u32 own_session(void);
extern int wxe_process_owner(uintptr_t, u32 *);
#ifndef _M_IX86
DISPATCH_IMPORT uint64_t WxeRestrict(u32, uintptr_t, uint64_t);
#endif
// The user of this process, whoever this thread runs as.
static int process_identity(u32 *out) {
#ifdef _M_IX86
    return wxe_call(0x31d, 19, (uintptr_t)out, 0, 0) == 1;
#else
    return WxeRestrict(19, (uintptr_t)out, 0) == 1;
#endif
}
static int thread_identity(u32 *out, u32 *level, u32 *session) {
    if (wxe_rpc_thread_identity(out)) {
        *level = wxe_rpc_thread_level();
        *session = own_session();
        return 1;
    }
    *level = *thread_level() & 3;
    *session = *thread_level() >> SESSION_SHIFT;
#ifndef _M_IX86
    // Set by the creator of this process for its first thread
    if (!*level && WxeRestrict(0, UINTPTR_MAX, 0) != WxeRestrict(1, 0, 0)) {
        *level = 2;
        *session = own_session();
    }
#endif
    return *level && WxeCurrentPrincipal(out);
}

typedef struct {
    u32 *sid;
    u32 attributes;
} SidAttributes;
typedef struct {
    uintptr_t handle;
    u32 principal, rights, type, level, session;
    u32 traverse; // attributes of SeChangeNotifyPrivilege, 0 once removed
    u32 borrowed; // from a thread, which would not see changes
    u32 live; // stands for the token of this process, not for a copy
    u32 inherit; // HANDLE_FLAG_INHERIT, see wxe_duplicate_token
    uint64_t limits;
    uintptr_t object; // shared by the handles DuplicateHandle made of one token
    u32 *acl; // set as default access list, never freed while a copy may read it
} Token;

enum { MAX_TOKENS = 32 };
static Token tokens[MAX_TOKENS];
static u32 generation, lock;

// Every Windows token holds SeChangeNotifyPrivilege, enabled by default. It
// lets a program open a file below folders it may not list, which is how WXE
// always opens files. No token here holds any other privilege.
enum { CHANGE_NOTIFY = 23, BY_DEFAULT = 1, ENABLED = 2, REMOVED = 4 };
static u32 process_traverse = BY_DEFAULT | ENABLED;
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

// PE32+ has a credential store in credentials.c, PE32 has none. A session has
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
#ifdef _M_IX86
int WIN(CredEnumerateW, 16) CredEnumerateW(const u16 *filter, u32 flags, u32 *count, void ***entries) {
    return empty_credentials(filter, flags, count, entries);
}
#endif
int WIN(CredEnumerateA, 16) CredEnumerateA(const char *filter, u32 flags, u32 *count, void ***entries) {
#ifndef _M_IX86
    // Say that there are entries this form cannot return.
    void CredFree(void *);
    int CredEnumerateW(const u16 *, u32, u32 *, void ***);
    if (count && entries && !(flags && filter) && CredEnumerateW(NULL, flags, count, entries)) {
        CredFree(*entries);
        *count = 0;
        *entries = NULL;
        return error(50);
    }
#endif
    return empty_credentials(filter, flags, count, entries);
}

static int allocate(u32 identity, u32 rights, u32 type, u32 level, u32 session, uintptr_t *out) {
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
        tokens[idx].session = session;
        tokens[idx].live = tokens[idx].inherit = tokens[idx].borrowed = 0;
        tokens[idx].traverse = BY_DEFAULT | ENABLED;
        tokens[idx].limits = 0x4000ull << 32; // none
        tokens[idx].acl = NULL;
        tokens[idx].object = handle;
        tokens[idx].handle = handle;
        leave();
        *out = handle;
        return 1;
    }
    leave();
    return error(4);
}
// Change the privilege of a token through all its handles.
static void set_traverse(uintptr_t handle, u32 state) {
    enter();
    const Token *token = &tokens[handle % MAX_TOKENS];
    if (token->handle == handle) {
        uintptr_t object = token->object;
        if (token->live) process_traverse = state;
        for (u32 i = 0; i < MAX_TOKENS; ++i)
            if (tokens[i].handle && (tokens[i].object == object || (tokens[i].live && token->live)))
                tokens[i].traverse = state;
    }
    leave();
}
#ifndef _M_IX86
#include "restricted.h"
#else
// A process stays in the session it was started in.
int WIN(SetTokenInformation, 16) SetTokenInformation(uintptr_t handle, u32 kind, const void *info, u32 length) {
    enum { SESSION = 12 };
    Token token;
    if (!lookup(handle, &token)) return error(6);
    if (kind != SESSION) return error(50);
    if (!info || length < sizeof(u32)) return error(24);
    return *(const u32 *)info == token.session ? 1 : error(1314);
}
#endif
// The new handle stands for the token of this process.
static void own_token(uintptr_t handle) {
    enter();
    Token *token = &tokens[handle % MAX_TOKENS];
    if (token->handle == handle) {
        token->live = 1;
        token->traverse = process_traverse;
    }
    leave();
}
// MAXIMUM_ALLOWED stands for every right the caller could ask for by name.
static u32 requested(u32 rights, u32 available) {
    const u32 maximum = 0x02000000;
    return rights & maximum ? (rights & ~maximum) | available : rights;
}
int WIN(OpenProcessToken, 12) OpenProcessToken(uintptr_t process, u32 rights, uintptr_t *out) {
    if (!out)
        return error(87);
    *out = 0;
    u32 owner[2] = {0, own_session()}; // principal and session
    if (process == UINTPTR_MAX) {
        if (!process_identity(owner))
            return error(5);
    } else if (!wxe_process_owner(process, owner)) {
        return 0;
    }
    const u32 known = 0xf01ff; // TOKEN_ALL_ACCESS
    rights = requested(rights, known);
    if (!(rights & known) || (rights & ~known))
        return error(5);
#ifdef _M_IX86
    if (!allocate(owner[0], rights, 1, 0, owner[1], out)) return 0;
    if (process == UINTPTR_MAX) own_token(*out);
    return 1;
#else
    uint64_t limits = process_limits(process);
    if (!limits && process != UINTPTR_MAX) return 0;
    if (!allocate(owner[0], rights, 1, 0, owner[1], out)) return 0;
    set_limits(*out, limits, process == UINTPTR_MAX);
    if (process == UINTPTR_MAX) own_token(*out);
    return 1;
#endif
}
static int duplicate(const Token *token, u32 rights, u32 type, u32 level, uintptr_t *out) {
    if (!allocate(token->principal, rights, type, level, token->session, out)) return 0;
    set_traverse(*out, token->traverse);
#ifndef _M_IX86
    set_limits(*out, token->limits, 0);
    set_acl(*out, token->acl);
#endif
    return 1;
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
    if (!WxeCurrentPrincipal(&current) || (current != token.principal && (current & 65535)))
        return error(5);
    return duplicate(&token, 8, 2, level, out);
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

// DuplicateHandle for a token. The new handle stands for the same token and
// has at most the rights of the source. Token handles exist only in their
// own process and cannot go to another one. The inheritance flag is kept
// and reported, but a child finds an invalid handle under that number.
int wxe_duplicate_token(uintptr_t source, uintptr_t handle, uintptr_t target, uintptr_t *out, u32 access, int inherit,
                        u32 flags) {
    enum { CLOSE_SOURCE = 1, SAME_ACCESS = 2 };
    if (!out || (flags & ~(u32)(CLOSE_SOURCE | SAME_ACCESS))) return error(87);
    if (source != UINTPTR_MAX || target != UINTPTR_MAX) return error(50);
    Token token;
    if (!lookup(handle, &token)) return error(6);
    if (flags & CLOSE_SOURCE) close_token(handle);
    access = flags & SAME_ACCESS ? token.rights : requested(access, token.rights);
    if (access & ~token.rights) return error(5);
    if (!allocate(token.principal, access, token.type, token.level, token.session, out)) return 0;
    enter();
    Token *copy = &tokens[*out % MAX_TOKENS];
    if (copy->handle == *out) {
        copy->live = token.live;
        copy->borrowed = token.borrowed;
        copy->inherit = !!inherit;
        copy->traverse = token.traverse;
        copy->limits = token.limits;
        copy->acl = token.acl;
        copy->object = token.object;
    }
    leave();
    return 1;
}

// Read or change the inheritance flag, -1 if this is no token.
int wxe_token_flags(uintptr_t handle, int change, u32 value) {
    int result = -1;
    enter();
    Token *token = &tokens[handle % MAX_TOKENS];
    if (handle && token->handle == handle) {
        if (change) token->inherit = value & 1;
        result = (int)token->inherit;
    }
    leave();
    return result;
}

// Do not attribute the current desktop to a different RPC identity.
static int desktop_owner(u32 principal);
static int desktop_member(u32 principal) {
    u32 current;
    if (!WxeCurrentPrincipal(&current))
        return 0;
    if (current != principal)
        return desktop_owner(principal);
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

// Identities in the order of a token, as in restricted.h
enum { TOKEN_USER_ID = 1, TOKEN_GROUP_ID = 2, TOKEN_ADMINS = 4, TOKEN_MEMBERS = 8, TOKEN_EVERYONE = 16, TOKEN_LOGON = 32 };

static u32 identity_size(u32 bit) {
    return bit == TOKEN_LOGON ? 20 : bit == TOKEN_MEMBERS || bit == TOKEN_EVERYONE ? 12 : 16;
}
static void identity_sid(u32 *out, u32 bit, u32 principal, u32 session) {
    if (bit == TOKEN_USER_ID || bit == TOKEN_GROUP_ID)
        sid(out, 22, bit, bit == TOKEN_USER_ID ? principal & 65535 : principal >> 16);
    else if (bit == TOKEN_ADMINS)
        sid(out, 5, 32, 544);
    else if (bit == TOKEN_LOGON) { // S-1-5-5-0-session
        sid(out, 5, 5, 0);
        out[0] = 0x301;
        out[4] = session;
    } else {
        out[0] = 0x101;
        out[1] = (bit == TOKEN_MEMBERS ? 5u : 1u) << 24;
        out[2] = bit == TOKEN_MEMBERS ? 11 : 0;
    }
}
static u32 list_size(u32 set) {
    u32 size = sizeof(uintptr_t);
    for (u32 bit = 1; bit < 64; bit <<= 1)
        if (set & bit) size += sizeof(SidAttributes) + identity_size(bit);
    return size;
}
// TOKEN_GROUPS: the count, the records, then their SIDs
static void list_identities(u32 *out, u32 set, u32 disabled, u32 principal, u32 session) {
    static const u8 order[] = {TOKEN_USER_ID, TOKEN_GROUP_ID, TOKEN_ADMINS, TOKEN_LOGON, TOKEN_MEMBERS, TOKEN_EVERYONE};
    SidAttributes *records = (SidAttributes *)((uintptr_t *)out + 1);
    u32 count = 0;
    for (u32 bit = 1; bit < 64; bit <<= 1) count += !!(set & bit);
    out[0] = count;
    u32 *id = (u32 *)(records + count);
    for (u32 i = 0; i < sizeof order; ++i) {
        u32 bit = order[i];
        if (!(set & bit)) continue;
        // SE_GROUP_USE_FOR_DENY_ONLY, or enabled, also as SE_GROUP_LOGON_ID
        *records++ = (SidAttributes){id, (disabled & bit ? 0x10 : 7) | (bit == TOKEN_LOGON ? 0xc0000000u : 0)};
        identity_sid(id, bit, principal, session);
        id += identity_size(bit) / 4;
    }
}
// Access to a new object without a descriptor: user and administrators
static u32 standard_acl(u32 *out, u32 principal) {
    out[0] = 2 | (8 + 2 * 24) << 16;
    out[1] = 2;
    for (u32 i = 0; i < 2; ++i) {
        u32 *ace = out + 2 + 6 * i;
        ace[0] = 24 << 16;
        ace[1] = 0x10000000; // GENERIC_ALL
        identity_sid(ace + 2, i ? TOKEN_ADMINS : TOKEN_USER_ID, principal, 0);
    }
    return 8 + 2 * 24;
}

int WIN(GetTokenInformation, 20) GetTokenInformation(uintptr_t h, u32 kind, u32 *out, u32 cap, u32 *length) {
    if (!length)
        return error(87);
    Token token = {0};
    token.level = 1;
    token.type = 1;
    token.session = own_session();
    token.limits = 0x4000ull << 32;
    token.traverse = process_traverse;
    if ((h == (uintptr_t)-5 || h == (uintptr_t)-6) && thread_identity(&token.principal, &token.level, &token.session)) {
        token.type = 2;
#ifndef _M_IX86
        token.limits = WxeRestrict(LIMITS_THREAD, UINTPTR_MAX, 0) & ~VALID;
#endif
    } else if (h == (uintptr_t)-5) {
        return error(1008);
    } else if (h == (uintptr_t)-4 || h == (uintptr_t)-6) {
        // Process and effective-token pseudo-handles are query-only.
        if (!process_identity(&token.principal))
            return error(5);
#ifndef _M_IX86
        token.limits = WxeRestrict(LIMITS_PROCESS, UINTPTR_MAX, 0) & ~VALID;
#endif
    } else {
        if (!lookup(h, &token))
            return error(6);
        if (!(token.rights & 8))
            return error(5);
    }
    u32 value = token.principal, disabled = token.limits & 255;
    u32 only = token.limits & 1 << 16 ? token.limits >> 8 & 255 : 0;
    u32 uid = value & 65535, gid = value >> 16, set = 0;
    u32 acl[14];
    if (kind == 2 || kind == 28) {
        set = TOKEN_GROUP_ID | TOKEN_EVERYONE | (uid ? 0 : TOKEN_ADMINS);
        if (desktop_member(value)) {
            set |= TOKEN_MEMBERS;
#ifndef _M_IX86
            if (token.session) set |= TOKEN_LOGON;
#endif
        }
        if (kind == 28) set &= TOKEN_LOGON;
        if (!set) return error(1168); // ERROR_NOT_FOUND, not part of a logon session
    }
    switch (kind) {
    case 1:
        *length = sizeof(SidAttributes) + 16;
        break; // TOKEN_USER
    case 2:
    case 28: // TokenLogonSid
        *length = list_size(set);
        break;
    case 4:
    case 5:
        *length = sizeof(uintptr_t) + 16;
        break;
    case 11: // TokenRestrictedSids
        *length = list_size(only);
        break;
    case 25: // TokenIntegrityLevel, label followed by S-1-16-RID
        *length = sizeof(SidAttributes) + 12;
        break;
    case 9:
        if (token.type != 2)
            return error(87);
        *length = 4;
        break;
    case 6: // TokenDefaultDacl
        *length = sizeof(uintptr_t) + (token.acl ? token.acl[0] >> 16 : standard_acl(acl, value));
        break;
#ifndef _M_IX86
    case 10: // TokenStatistics
        *length = 56;
        break;
    case 19: // TokenLinkedToken, there is no second token of a split logon
        return error(1312);
    case 30: // TokenCapabilities
    case 31: // TokenAppContainerSid
        *length = sizeof(uintptr_t);
        break;
    case 15: // TokenSandBoxInert
    case 21: // TokenHasRestrictions
    case 23: // TokenVirtualizationAllowed
    case 24: // TokenVirtualizationEnabled
    case 26: // TokenUIAccess
    case 27: // TokenMandatoryPolicy
#endif
    case 3: // TokenPrivileges
        *length = token.traverse ? 16 : 4;
        break;
    case 8:
    case 12: // TokenSessionId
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
        entry->attributes = disabled & TOKEN_USER_ID ? 0x10 : 0;
        identity_sid(single, TOKEN_USER_ID, value, 0);
        break;
    case 2:
    case 28:
        list_identities(out, set, disabled, value, token.session);
        break;
    case 11:
        list_identities(out, only, 0, value, token.session);
        break;
    case 4:
    case 5: {
        u32 *id = (u32 *)((uintptr_t *)out + 1);
        *(uintptr_t *)out = (uintptr_t)id;
        sid(id, 22, kind == 4 ? 1 : 2, kind == 4 ? uid : gid);
        break;
    }
    case 6: {
        const u32 *from = token.acl ? token.acl : acl;
        u32 *to = (u32 *)((uintptr_t *)out + 1);
        *(uintptr_t *)out = (uintptr_t)to;
        for (u32 i = 0; i < from[0] >> 18; ++i) to[i] = from[i];
        break;
    }
    case 3:
        if (!token.traverse) break;
        out[0] = 1;
        out[1] = CHANGE_NOTIFY;
        out[3] = token.traverse;
        break;
    case 8:
        out[0] = token.type;
        break;
    case 9:
        out[0] = token.level;
        break;
    case 10:
        // Identifiers, then no expiration, type, level and the two counts.
        // A changed token has a new handle, so the handle names its state.
        out[0] = out[12] = (u32)h;
        out[2] = token.session;
        out[4] = ~0u;
        out[5] = 0x7fffffff;
        out[6] = token.type;
        out[7] = token.type == 2 ? token.level : 0;
        out[10] = 2 + !uid + (desktop_member(value) ? 1 + !!token.session : 0);
        out[11] = token.traverse != 0;
        break;
    case 12:
        out[0] = token.session;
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
        if (single[2] > token.limits >> 32) single[2] = token.limits >> 32;
        break;
    case 20:
        out[0] = uid == 0 && !(disabled & TOKEN_ADMINS);
        break;
    case 21:
        out[0] = token.limits != 0x4000ull << 32;
        break;
    case 27:
        out[0] = 1; // TOKEN_MANDATORY_POLICY_NO_WRITE_UP
        break;
    default:
        out[0] = 0;
        break; // no capabilities or AppContainer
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
    const u32 known = 0xf01ff; // TOKEN_ALL_ACCESS
    access = requested(access, known);
#ifndef _M_IX86
    if (wxe_is_child(thread))
        return (access & 14) && !(access & ~0x2000eu) ? open_first_thread(thread, access, out) : error(5);
#endif
    if (thread != UINTPTR_MAX - 1)
        return error(6);
    u32 identity, level, session;
    if (!thread_identity(&identity, &level, &session))
        return error(1008);
    if (!(access & known) || (access & ~known))
        return error(5);
    if (!allocate(identity, access, 2, level, session, out)) return 0;
    enter();
    if (tokens[*out % MAX_TOKENS].handle == *out) tokens[*out % MAX_TOKENS].borrowed = 1;
    leave();
#ifndef _M_IX86
    set_limits(*out, WxeRestrict(LIMITS_THREAD, 0, 0) & ~VALID, 0);
#endif
    return 1;
}
int WIN(RevertToSelf, 0) RevertToSelf(void) {
    wxe_rpc_revert();
    *thread_level() = 0;
#ifndef _M_IX86
    if (!WxeRestrict(RUN_AS_PROCESS, 0, 0)) return 0;
#endif
    u32 identity;
    return WxeCurrentPrincipal(&identity) ? 1 : error(5);
}
// There is no anonymous user here that a thread could act as. Say so, then the
// caller knows that it still has its own rights.
int WIN(ImpersonateAnonymousToken, 4) ImpersonateAnonymousToken(uintptr_t thread) {
    return error(thread ? 5 : 6);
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
    uint64_t limits = 0;
    if (!h) {
        if (!WxeCurrentPrincipal(&identity))
            return error(5);
#ifndef _M_IX86
        limits = WxeRestrict(LIMITS_THREAD, 0, 0);
#endif
    } else {
        Token token;
        if (!lookup(h, &token))
            return error(6);
        if (token.type != 2 || !(token.rights & 8))
            return error(1349);
        identity = token.principal;
        limits = token.limits;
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
#ifndef _M_IX86
    u32 bit = identity_of(group, identity, own_session());
    if (bit == ID_LOGON && desktop_member(identity)) *member = 1;
    if (limits & bit || (limits & HAS_ONLY && !(limits >> 8 & bit))) *member = 0;
#else
    (void)limits;
#endif
    return 1;
}

#ifdef _M_IX86
#include "../identity.h"
#else
DISPATCH_IMPORT int GetUserNameW(u16 *, u32 *);
DISPATCH_IMPORT int GetComputerNameW(u16 *, u32 *);
#endif

// Well-known accounts that exist on every system.
typedef struct {
    u32 sid[4];
    const u16 *account, *authority;
    u32 type;
} KnownAccount;
static const KnownAccount known_accounts[] = {
    {{0x101, 1u << 24, 0, 0}, L"Everyone", L"", 5},
    {{0x101, 5u << 24, 18, 0}, L"SYSTEM", L"NT AUTHORITY", 5},
    {{0x201, 5u << 24, 32, 544}, L"Administrators", L"BUILTIN", 4},
    {{0x201, 5u << 24, 32, 545}, L"Users", L"BUILTIN", 4},
};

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
        for (u32 i = 0; i < sizeof known_accounts / sizeof *known_accounts; ++i) {
            if (EqualSid(id, (const u8 *)known_accounts[i].sid)) {
                account = known_accounts[i].account;
                authority = known_accounts[i].authority;
                type = known_accounts[i].type;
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

// The name part of an account, without regard to ASCII case.
static int same_name(const u16 *a, const u16 *b, u32 n) {
    for (u32 i = 0; i < n; ++i) {
        u16 x = a[i], y = b[i];
        if (x >= 'a' && x <= 'z') x -= 32;
        if (y >= 'a' && y <= 'z') y -= 32;
        if (x != y || !y) return 0;
    }
    return !b[n];
}
int WIN(LookupAccountNameW, 28)
LookupAccountNameW(const u16 *system, const u16 *name, void *out, u32 *bytes, u16 *domain, u32 *domain_len, u32 *use) {
    if (!name || !bytes || !domain_len || !use) return error(87);
    if (system && *system && !(system[0] == '.' && !system[1])) return error(50);
    u16 user[257], host[257];
    u32 identity, own[4], n = 257, m = 257, split = 0, length = 0;
    if (!WxeCurrentPrincipal(&identity) || !GetUserNameW(user, &n) || !GetComputerNameW(host, &m)) return error(5);
    for (; name[length]; ++length)
        if (name[length] == '\\') split = length + 1;
    const u16 *account = name + split, *authority = NULL;
    const u32 *id = NULL;
    u32 type = 1;
    sid(own, 22, 1, identity & 65535);
    if (same_name(account, user, length - split) &&
        (!split || same_name(name, host, split - 1) || (split == 2 && *name == '.'))) {
        id = own;
        authority = host;
    }
    for (u32 i = 0; !id && i < sizeof known_accounts / sizeof *known_accounts; ++i) {
        const KnownAccount *k = &known_accounts[i];
        if (!same_name(account, k->account, length - split) || (split && !same_name(name, k->authority, split - 1))) continue;
        id = k->sid;
        authority = k->authority;
        type = k->type;
    }
    if (!id) return error(1332); // ERROR_NONE_MAPPED
    u32 size = 8 + 4 * ((const u8 *)id)[1], units = 0;
    while (authority[units]) ++units;
    if (!out || *bytes < size || !domain || *domain_len <= units) {
        *bytes = size;
        *domain_len = units + 1;
        return error(122);
    }
    for (u32 i = 0; i < size / 4; ++i) ((u32 *)out)[i] = id[i];
    for (u32 i = 0; i <= units; ++i) domain[i] = authority[i];
    *bytes = size;
    *domain_len = units;
    *use = type;
    return 1;
}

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
static int add_access_ace(WxeAcl *acl, u32 revision, u32 kind, u32 flags, u32 mask, const u8 *sid) {
    if (!IsValidSid(sid)) return error(1337);
    if (revision < 2 || revision > 4) return error(1306);
    u8 *ace = acl ? acl_position(acl, acl->count) : NULL;
    if (!ace) return error(1336);
    u32 size = 8 + GetLengthSid(sid);
    if (size > acl->bytes - (size_t)(ace - (u8 *)acl)) return error(1344);
    ace[0] = (u8)kind;
    ace[1] = (u8)flags;
    ace[3] = 0;
    ace[2] = (u8)size;
    for (unsigned i = 0; i < 4; ++i) ace[4+i] = (u8)(mask >> (i*8));
    for (unsigned i = 8; i < size; ++i) ace[i] = sid[i-8];
    if (revision > acl->revision) acl->revision = (u8)revision;
    ++acl->count;
    return 1;
}
int WIN(AddAccessAllowedAce, 16) AddAccessAllowedAce(WxeAcl *acl, u32 revision, u32 mask, const u8 *sid) {
    return add_access_ace(acl, revision, 0, 0, mask, sid);
}
int WIN(AddAccessDeniedAce, 16) AddAccessDeniedAce(WxeAcl *acl, u32 revision, u32 mask, const u8 *sid) {
    return add_access_ace(acl, revision, 1, 0, mask, sid);
}
int WIN(AddAccessDeniedAceEx, 20) AddAccessDeniedAceEx(WxeAcl *acl, u32 revision, u32 flags, u32 mask, const u8 *sid) {
    if (flags & ~0x1fu) return error(1004); // ERROR_INVALID_FLAGS
    return add_access_ace(acl, revision, 1, flags, mask, sid);
}
int WIN(IsValidAcl, 4) IsValidAcl(WxeAcl *acl) {
    if (!acl_position(acl, acl ? acl->count : 0)) return error(1336);
    // Entries of these types hold a mask and a SID, see AddAce and AddMandatoryAce.
    for (u32 i = 0; i < acl->count; ++i) {
        const u8 *ace = acl_position(acl, i);
        u32 length = ace[2] | ((u32)ace[3] << 8);
        if ((ace[0] <= 3 || ace[0] == 0x11) &&
            (length < 16 || !IsValidSid(ace + 8) || length < 8 + GetLengthSid(ace + 8))) return error(1336);
    }
    return 1;
}
// The integrity level of an object, S-1-16-level, for its system list
int WIN(AddMandatoryAce, 20) AddMandatoryAce(WxeAcl *acl, u32 revision, u32 flags, u32 policy, const u8 *label) {
    enum { SYSTEM_MANDATORY_LABEL_ACE_TYPE = 0x11, NO_WRITE_UP = 1, NO_READ_UP = 2, NO_EXECUTE_UP = 4 };
    if (!IsValidSid(label)) return error(1337);
    if (label[1] != 1 || label[7] != 16 || (policy & ~(u32)(NO_WRITE_UP | NO_READ_UP | NO_EXECUTE_UP)) || flags > 0x1f)
        return error(87);
    if (!acl_position(acl, acl ? acl->count : 0)) return error(1336);
    u8 *ace = acl_position(acl, acl->count);
    if (!AddAccessAllowedAce(acl, revision, policy, label)) return 0;
    ace[0] = SYSTEM_MANDATORY_LABEL_ACE_TYPE;
    ace[1] = (u8)flags;
    return 1;
}
typedef struct {
    void *multiple;
    u32 operation, form, type;
    const void *name;
} Trustee;
void WIN(BuildTrusteeWithSidW, 8) BuildTrusteeWithSidW(Trustee *trustee, const void *id) {
    // No multiple trustee, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN
    if (trustee) *trustee = (Trustee){0, 0, 0, 0, id};
}
static int key_object(u32);
static u32 set_key_list(uintptr_t, u32, const u8 *, const WxeAcl *, int);
static u32 set_named_key_list(const u16 *, u32, u32, const u8 *, const WxeAcl *);
enum { SE_SERVICE = 2 };
#ifdef _M_IX86
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
#endif
int WIN(SetServiceObjectSecurity, 12) SetServiceObjectSecurity(uintptr_t, u32, const u32 *);
int WIN(QueryServiceObjectSecurity, 20) QueryServiceObjectSecurity(uintptr_t, u32, void *, u32, u32 *);
// LABEL_SECURITY_INFORMATION of a window station or desktop
enum { LABEL_INFO = 0x10, LABEL_ACE = 0x11 };
static u32 set_window_label(uintptr_t object, const void *sacl) {
    if (!sacl) return wxe_window_object_set_label(object, NULL);
    const u32 *acl = sacl;
    if (!IsValidAcl((WxeAcl *)sacl)) return 1336;
    if (!acl[1]) return wxe_window_object_set_label(object, NULL);
    const u8 *sid = (const u8 *)(acl + 4);
    if (acl[1] != 1 || (acl[2] & 0xff) != LABEL_ACE || acl[2] >> 16 != 20 || sid[0] != 1 || sid[1] != 1 || sid[7] != 16)
        return 1336;
    u32 principal, label[WINDOW_LABEL / 4];
    if (!WxeCurrentPrincipal(&principal)) return 5;
#ifdef _M_IX86
    u32 own = principal & 65535 ? 0x2000 : 0x3000;
#else
    u32 own = limits_level(WxeRestrict(LIMITS_THREAD, UINTPTR_MAX, 0) & ~VALID, principal);
#endif
    if (acl[6] > own) return 1314; // ERROR_PRIVILEGE_NOT_HELD
    __builtin_memcpy(label, acl, sizeof label);
    label[0] = (acl[0] & 0xffff) | sizeof label << 16;
    return wxe_window_object_set_label(object, label);
}
static u32 window_label(uintptr_t object, void **sacl, void **descriptor) {
    u32 *sd = sid_alloc(20 + WINDOW_LABEL);
    if (!sd) return 8;
    int size = wxe_window_object_label(object, sd + 5);
    if (size < 0) {
        sid_free(sd);
        return 6;
    }
    sd[0] = 0x80000001u | (size ? 0x10u << 16 : 0); // SE_SACL_PRESENT
    sd[1] = sd[2] = sd[4] = 0;
    sd[3] = size ? 20 : 0;
    if (sacl && size) *sacl = sd + 5;
    *descriptor = sd;
    return 0;
}
u32 WIN(SetSecurityInfo, 28) SetSecurityInfo(uintptr_t object, u32 type, u32 info, const void *owner, const void *group, const void *dacl,
                    const void *sacl) {
    (void)group;
    if (!object) return 6;
    if (key_object(type)) return set_key_list(object, info, owner, dacl, 1);
    if (type == SE_WINDOW_OBJECT) {
        if ((info & 0x0fffffffu) == LABEL_INFO) return set_window_label(object, sacl);
        if ((info & 0x0fffffffu) != 4) return 50;
        if (dacl && !IsValidAcl((WxeAcl *)dacl)) return 1336;
        return wxe_window_object_restrict(object, dacl, dacl ? ((const WxeAcl *)dacl)->bytes : 0);
    }
    // Services keep a list. The upper bits say whether it is protected from
    // inheritance, of which there is none.
    if (type != SE_SERVICE || (info & 0x0fffffffu) != 4) return 50;
    if (dacl && !IsValidAcl((WxeAcl *)dacl)) return 1336;
    u32 size = dacl ? ((const WxeAcl *)dacl)->bytes : 0;
    u32 *sd = sid_alloc(20 + size);
    if (!sd) return 8;
    sd[0] = 0x80040001;
    sd[1] = sd[2] = sd[3] = 0;
    sd[4] = dacl ? 20 : 0;
    if (dacl) __builtin_memcpy(sd + 5, dacl, size);
    u32 status = SetServiceObjectSecurity(object, 4, sd) ? 0 : GetLastError();
    sid_free(sd);
    return status;
}
#ifndef _M_IX86
// anyOS stores no access list with an object and evaluates no conditions.
// Say so, the caller must not believe that its rule is in force.
int WIN(AddConditionalAce, 32) AddConditionalAce(WxeAcl *acl, u32 revision, u32 flags, u32 type, u32 mask, const u8 *id, const u16 *condition,
                      u32 *length) {
    (void)acl, (void)revision, (void)flags, (void)type, (void)mask, (void)id, (void)condition, (void)length;
    return error(50);
}
u32 WIN(SetNamedSecurityInfoW, 28) SetNamedSecurityInfoW(const u16 *name, u32 type, u32 info, const void *owner, const void *group, const void *dacl,
                          const void *sacl) {
    (void)group, (void)sacl;
    if (!name) return 87;
    return key_object(type) ? set_named_key_list(name, type, info, owner, dacl) : 50;
}
// HKEY_CURRENT_USER is resolved again for every call, nothing is cached.
u32 WIN(RegDisablePredefinedCache, 0) RegDisablePredefinedCache(void) { return 0; }
// There is no dump writer. Crash reporters expect an HRESULT as the error.
int WIN(MiniDumpWriteDump, 28) MiniDumpWriteDump(uintptr_t process, u32 id, uintptr_t file, u32 type, const void *exception, const void *streams,
                      const void *callback) {
    (void)process, (void)id, (void)file, (void)type, (void)exception, (void)streams, (void)callback;
    return error(0x80070032u);
}
#endif

typedef struct {
    u32 permissions, mode, inheritance;
    void *multiple;
    u32 operation, form, type;
    const u8 *sid;
} ExplicitAccess;
_Static_assert(sizeof(ExplicitAccess) == (sizeof(void *) == 4 ? 32 : 48), "EXPLICIT_ACCESS_W");

enum { ACE_ALLOW, ACE_DENY, ACE_INHERITED = 0x10, GRANT = 1, SET, DENY, REVOKE };
static u32 ace_bytes(const u8 *ace) { return ace[2] | ((u32)ace[3] << 8); }

// The rights an explicit entry of the old list keeps after the changes.
// Returns 0 for an entry that goes away.
static int keep_ace(const u8 *ace, u32 count, const ExplicitAccess *entries, u32 *mask) {
    u32 length = ace_bytes(ace);
    if (ace[0] > ACE_DENY || (ace[1] & ACE_INHERITED)) return 1; // Object and inherited entries stay.
    if (length < 16) return 1;
    *mask = *(const u32 *)(ace + 4);
    for (u32 i = 0; i < count; ++i) {
        const ExplicitAccess *e = &entries[i];
        if (!EqualSid(ace + 8, e->sid)) continue;
        if (e->mode == SET || (e->mode == REVOKE && ace[0] == ACE_ALLOW)) return 0;
        if (e->mode == GRANT && ace[0] == ACE_DENY) {
            *mask &= ~e->permissions;
            if (!*mask) return 0;
        }
    }
    return 1;
}
static void copy_aces(WxeAcl *acl, u8 **out, const WxeAcl *old, u32 from, u32 to,
                      u32 count, const ExplicitAccess *entries) {
    for (u32 i = from; i < to; ++i) {
        const u8 *ace = acl_position((WxeAcl *)old, i);
        u32 mask = *(const u32 *)(ace + 4), length = ace_bytes(ace);
        if (!keep_ace(ace, count, entries, &mask)) continue;
        for (u32 n = 0; n < length; ++n) (*out)[n] = ace[n];
        *(u32 *)(*out + 4) = mask;
        *out += length;
        ++acl->count;
    }
}
static void add_aces(WxeAcl *acl, u8 **out, int deny, u32 count, const ExplicitAccess *entries) {
    for (u32 i = 0; i < count; ++i) {
        const ExplicitAccess *e = &entries[i];
        if (e->mode == REVOKE || (e->mode == DENY) != deny) continue;
        u32 length = 8 + GetLengthSid(e->sid);
        u8 *ace = *out;
        ace[0] = deny ? ACE_DENY : ACE_ALLOW;
        ace[1] = (u8)e->inheritance;
        ace[2] = (u8)length;
        ace[3] = 0;
        *(u32 *)(ace + 4) = e->permissions;
        for (u32 n = 8; n < length; ++n) ace[n] = e->sid[n - 8];
        *out += length;
        ++acl->count;
    }
}

// Construct a new discretionary ACL in caller memory. No principal lookup
// or mutation of native file permissions takes place here. New denials come
// first, then the old ones, new grants and the rest of the old list.
u32 WIN(SetEntriesInAclW, 16)
SetEntriesInAclW(u32 count, const ExplicitAccess *entries, const WxeAcl *old, WxeAcl **result) {
    if (!result) return 87;
    *result = NULL;
    if ((count && !entries) || (!count && !old) || count > (65535 - sizeof(WxeAcl)) / 16) return 87;
    u32 bytes = sizeof(WxeAcl), denials = 0;
    if (old) {
        const u8 *end = acl_position((WxeAcl *)old, old->count);
        if (!end) return 1336;
        bytes = (u32)(end - (const u8 *)old);
        for (u32 i = 0; i < old->count; ++i) {
            const u8 *ace = acl_position((WxeAcl *)old, i);
            u32 length = ace_bytes(ace);
            if (length < 8 || (ace[0] <= ACE_DENY &&
                (length < 16 || !IsValidSid(ace + 8) || length < 8 + GetLengthSid(ace + 8)))) return 1336;
            if (denials == i && ace[0] == ACE_DENY && !(ace[1] & ACE_INHERITED)) ++denials;
        }
    }
    for (u32 i = 0; i < count; ++i) {
        const ExplicitAccess *e = &entries[i];
        if (e->multiple || e->operation || e->form || e->mode < GRANT || e->mode > REVOKE)
            return 50;
        if (e->inheritance & ~0x1fu) return 87;
        if (!IsValidSid(e->sid)) return 1337;
        bytes += 8 + GetLengthSid(e->sid);
        if (bytes > 65535) return 1344;
    }
    WxeAcl *acl = sid_alloc(bytes);
    if (!acl) return 8;
    *acl = (WxeAcl){old ? old->revision : 2, 0, 0, 0, 0};
    u8 *out = (u8 *)(acl + 1);
    add_aces(acl, &out, 1, count, entries);
    copy_aces(acl, &out, old, 0, denials, count, entries);
    add_aces(acl, &out, 0, count, entries);
    copy_aces(acl, &out, old, denials, old ? old->count : 0, count, entries);
    acl->bytes = (u16)(out - (u8 *)acl);
    *result = acl;
    return 0;
}

// Privileges have their documented values. Tokens hold ChangeNotify only, so
// enabling another one succeeds with ERROR_NOT_ALL_ASSIGNED, as on Windows.
int WIN(LookupPrivilegeValueW, 12) LookupPrivilegeValueW(const u16 *system, const u16 *name, u32 *luid) {
    static const char names[] = "CreateToken\0AssignPrimaryToken\0LockMemory\0IncreaseQuota\0MachineAccount\0Tcb\0"
        "Security\0TakeOwnership\0LoadDriver\0SystemProfile\0Systemtime\0ProfileSingleProcess\0"
        "IncreaseBasePriority\0CreatePagefile\0CreatePermanent\0Backup\0Restore\0Shutdown\0Debug\0Audit\0"
        "SystemEnvironment\0ChangeNotify\0RemoteShutdown\0Undock\0SyncAgent\0EnableDelegation\0ManageVolume\0"
        "Impersonate\0CreateGlobal\0TrustedCredManAccess\0Relabel\0IncreaseWorkingSet\0TimeZone\0"
        "CreateSymbolicLink\0DelegateSessionUserImpersonate\0";
    if (!name || !luid) return error(87);
    if (system && *system) return error(50);
    u32 value = 2;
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
    return error(1313); // ERROR_NO_SUCH_PRIVILEGE
}
int WIN(AdjustTokenPrivileges, 24)
AdjustTokenPrivileges(uintptr_t handle, int disable_all, const u32 *next, u32 bytes, u32 *previous, u32 *needed) {
    Token token;
    if (!lookup(handle, &token)) return error(6);
    if (!(token.rights & 0x20)) return error(5); // TOKEN_ADJUST_PRIVILEGES
    if (!disable_all && !next) return error(87);
    u32 state = token.traverse, missing = 0;
    if (disable_all) state &= ~(u32)ENABLED;
    for (u32 i = 0; !disable_all && i < next[0]; ++i) {
        const u32 *entry = next + 1 + 3 * i;
        if (!state || entry[0] != CHANGE_NOTIFY || entry[1]) missing = 1;
        else if (entry[2] & REMOVED) state = 0;
        else state = (state & ~(u32)ENABLED) | (entry[2] & ENABLED);
    }
    if (previous) {
        int changed = state != token.traverse;
        if (!needed) return error(998);
        if (!(token.rights & 8)) return error(5); // TOKEN_QUERY
        *needed = changed ? 16 : 4;
        if (bytes < *needed) return error(122);
        previous[0] = changed;
        if (changed) {
            previous[1] = CHANGE_NOTIFY;
            previous[2] = 0;
            previous[3] = token.traverse;
        }
    }
    if (state != token.traverse && token.borrowed) return error(50);
    if (state != token.traverse) set_traverse(handle, state);
    SetLastError(missing ? 1300 : 0); // ERROR_NOT_ALL_ASSIGNED
    return 1;
}
#ifdef _M_IX86
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WIN(LookupPrivilegeValueA, 12) LookupPrivilegeValueA(const char *system, const char *name, u32 *luid) {
    u16 wide[64], host[2] = {system && *system ? 'x' : 0};
    if (!name) return error(87);
    if (!MultiByteToWideChar(0, 0, name, -1, wide, 64)) return error(1313);
    return LookupPrivilegeValueW(host, wide, luid);
}
#endif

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

static u32 descriptor_length(const WxeDescriptor *);
// An absolute view of a descriptor. The parts stay in the original.
static int descriptor_view(const WxeDescriptor *d, WxeDescriptor *view) {
    if (!descriptor_length(d)) return 0;
    *view = (WxeDescriptor){.revision = 1, .control = d->control & 0x7fff};
    if (d->control & 0x8000) {
        const u32 *at = (const u32 *)d + 1;
        u8 *base = (u8 *)d;
        view->owner = at[0] ? base + at[0] : NULL;
        view->group = at[1] ? base + at[1] : NULL;
        view->sacl = at[2] ? (WxeAcl *)(base + at[2]) : NULL;
        view->dacl = at[3] ? (WxeAcl *)(base + at[3]) : NULL;
    } else {
        view->owner = d->owner, view->group = d->group;
        view->sacl = d->sacl, view->dacl = d->dacl;
    }
    if (!(d->control & 16)) view->sacl = NULL;
    if (!(d->control & 4)) view->dacl = NULL;
    return 1;
}

#ifdef _M_IX86
// Root represents Administrators and LocalSystem.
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

// Translate a list of allow entries with an exact native mapping: full
// control for Administrators and LocalSystem, optionally reading for
// everyone. A grant to Users is redundant only when Everyone has the same
// access. Native children take over the mode, so in a directory each grant
// must also apply to them, in one entry or in two.
static u32 list_mode(WxeAcl *acl, int directory, u32 *mode) {
    enum { ADMINS, SYSTEM, EVERYONE, USERS, SELF = 1, CHILDREN = 2 };
    if (!acl) return 50;
    if (!acl_position(acl, acl->count)) return 1336;
    u32 granted[4] = {0};
    const u8 *ace = (const u8 *)(acl + 1);
    for (u32 i = 0; i < acl->count; ++i, ace += ace_bytes(ace)) {
        const u32 *words = (const u32 *)ace;
        u32 length = ace_bytes(ace), who;
        if (ace[0] || (length != 20 && length != 24)) return 50;
        if (length == 24 && words[2] == 0x201 && words[3] == 0x05000000 && words[4] == 32 &&
            (words[5] == 544 || words[5] == 545))
            who = words[5] == 544 ? ADMINS : USERS;
        else if (length == 20 && words[2] == 0x101 && words[3] == 0x05000000 && words[4] == 18) who = SYSTEM;
        else if (length == 20 && words[2] == 0x101 && words[3] == 0x01000000 && !words[4]) who = EVERYONE;
        else return 50;
        // The generic and the file specific form of the same rights.
        int full = words[1] == 0x10000000 || words[1] == 0x001f01ff;
        int read = words[1] == 0xa0000000 || words[1] == 0x001200a9;
        if (who <= SYSTEM ? !full : !read) return 50;
        if (!ace[1]) granted[who] |= SELF;
        else if (ace[1] == 3) granted[who] |= SELF | CHILDREN;
        else if (ace[1] == 11) granted[who] |= CHILDREN; // inherit only
        else return 50;
    }
    u32 all = directory ? SELF | CHILDREN : SELF;
    for (u32 i = 0; i < 4; ++i) {
        granted[i] &= all;
        if (granted[i] != all && (granted[i] || i <= SYSTEM)) return 50;
    }
    if (granted[USERS] && !granted[EVERYONE]) return 50;
    *mode = granted[EVERYONE] ? 0xf11 : 0xf00;
    return 0;
}
u32 wxe_directory_mode(const WxeDescriptor *d, u32 *mode) {
    WxeDescriptor sd;
    if (!descriptor_view(d, &sd)) return 1338;
    // Present, defaulted, inheritance hints and protected
    if (sd.group || sd.sacl || (sd.control & ~0x150cu) || !(sd.control & 4)) return 50;
    if (sd.owner && !root_owner(sd.owner)) return 50;
    return list_mode(sd.dacl, 1, mode);
}

// Files and directories only, and only lists the native mode can express.
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
// Trustees given by SID look the same in both character sets.
u32 WIN(SetEntriesInAclA, 16)
SetEntriesInAclA(u32 count, const ExplicitAccess *entries, const WxeAcl *old, WxeAcl **result) {
    return SetEntriesInAclW(count, entries, old, result);
}
u32 WIN(SetNamedSecurityInfoW, 28) SetNamedSecurityInfoW(const u16 *name, u32 type, u32 info, const void *owner, const void *group, void *dacl,
                          const void *sacl) {
    enum { FILE_OBJECT = 1, OWNER = 1, DACL = 4, UNPROTECTED = 0x20000000, PROTECTED = 0x80000000 };
    (void)group, (void)sacl;
    if (!name) return 87;
    if (key_object(type)) return set_named_key_list(name, type, info, owner, dacl);
    if (type != FILE_OBJECT || !(info & DACL) || (info & ~(OWNER | DACL | UNPROTECTED | PROTECTED))) return 50;
    if (info & OWNER) {
        if (!owner) return 87;
        if (!root_owner(owner)) return 50;
    }
    u32 attributes = GetFileAttributesW(name), mode = 0, status;
    if (attributes == UINT32_MAX) return GetLastError();
    // An empty list that is open to inheritance takes the parent's rights.
    WxeAcl *acl = dacl;
    if (!((info & UNPROTECTED) && acl && !acl->count) && (status = list_mode(acl, !!(attributes & 16), &mode)))
        return status;
    return wxe_call(0x2d8, U(name), mode, 1, 0) ? 0 : GetLastError();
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

// Change the DACL of a new or an existing descriptor, whose other parts
// stay. Unsupported trustees, ownership changes and audit rules must never
// become null grants.
u32 WIN(BuildSecurityDescriptorW, 36)
BuildSecurityDescriptorW(const void *owner, const void *group, u32 count, const ExplicitAccess *entries,
                         u32 audits, const void *audit, const void *old, u32 *size, void **result) {
    if (!size || !result) return 87;
    *size = 0;
    *result = NULL;
    if (owner || group || audits || audit) return 50;
    if (!entries || !count || count > 256) return 87;
    WxeDescriptor sd = {.revision = 1};
    if (old && !descriptor_view(old, &sd)) return 1338;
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
    if (!status) status = SetEntriesInAclW(count, copy, sd.dacl, &acl);
    sid_free(copy);
    if (status) return status;
    sd.control = (sd.control & ~8u) | 4;
    sd.dacl = acl;
    u32 bytes = 0;
    MakeSelfRelativeSD(&sd, NULL, &bytes); // Only measures.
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
    // An absolute descriptor may name a list that its owner has already freed.
    // Only its header is read here. IsValidSecurityDescriptor follows it.
    if (!d || d->revision != 1 || ((d->control & 0x8000) && !descriptor_length(d))) return error(1338);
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

#include "key_security.h"
#include "com_access.h"
#include "file_security.h"
u32 WIN(GetNamedSecurityInfoW, 32) GetNamedSecurityInfoW(const u16 *name, u32 type, u32 info,
        void **owner, void **group, void **dacl, void **sacl, void **descriptor) {
    if (descriptor) *descriptor = NULL;
    if (owner) *owner = NULL;
    if (group) *group = NULL;
    if (dacl) *dacl = NULL;
    if (sacl) *sacl = NULL;
    if (!name || !descriptor || !info) return 87;
    if (key_object(type)) return named_key_descriptor(name, type, info, owner, group, dacl, descriptor);
    if (type != 1) return 50;
    u32 status, *sd = sid_alloc(FILE_DESCRIPTOR_MAX);
    if (!sd) return 8;
    if (!wxe_file_descriptor(name, info, sd, &status)) {
        sid_free(sd);
        return status;
    }
    if (owner && sd[1]) *owner = (u8 *)sd + sd[1];
    if (group && sd[2]) *group = (u8 *)sd + sd[2];
    if (dacl && sd[4]) *dacl = (u8 *)sd + sd[4];
    *descriptor = sd;
    return 0;
}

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
    if (key_object(type)) return key_descriptor(object, info, owner, group, dacl, descriptor);
    if (type == SE_SERVICE && info == 4) {
        u32 size = 0;
        if (QueryServiceObjectSecurity(object, 4, NULL, 0, &size) || GetLastError() != 122) return GetLastError();
        u32 *sd = sid_alloc(size);
        if (!sd) return 8;
        if (!QueryServiceObjectSecurity(object, 4, sd, size, &size)) {
            u32 status = GetLastError();
            sid_free(sd);
            return status;
        }
        if (dacl && sd[4]) *dacl = (u8 *)sd + sd[4];
        *descriptor = sd;
        return 0;
    }
#ifndef _M_IX86
    if (type == 6 && !(info & ~7u) && GetFileType(object) == 3) {
        uintptr_t parts = (uintptr_t)info << 32;
        u32 size = (u32)WxeNamedPipe(13, object, 0, (void *)parts);
        if (!size) return GetLastError();
        u32 *sd = sid_alloc(size);
        if (!sd) return 8;
        // The descriptor of a pipe never changes, so neither does its size.
        if (WxeNamedPipe(13, object, (uintptr_t)sd, (void *)(parts | size)) != size) {
            u32 status = GetLastError();
            sid_free(sd);
            return status;
        }
        void **out[] = {owner, group, dacl};
        const u8 field[] = {1, 2, 4};
        for (unsigned i = 0; i < 3; ++i)
            if (out[i] && sd[field[i]]) *out[i] = (u8 *)sd + sd[field[i]];
        *descriptor = sd;
        return 0;
    }
#endif
    if (type == SE_WINDOW_OBJECT && info == LABEL_INFO) return window_label(object, sacl, descriptor);
    if ((type != 6 && type != SE_WINDOW_OBJECT) || (info & ~7u)) return 50;
    u32 identity[2], caller, own[256];
    int listed = 0;
    if (type == SE_WINDOW_OBJECT) {
        listed = wxe_window_object_list(object, own, sizeof own);
        if (listed < 0) return 6;
        if (!process_identity(identity)) return 5;
    } else if (object == UINTPTR_MAX) {
        if (!process_identity(identity) || (wxe_rpc_thread_identity(&caller) && caller != identity[0])) return 5;
    } else if (!wxe_process_owner(object, identity)) {
        return GetLastError() == 5 ? 5 : 50;
    }
    if (!(info & 4)) return describe_owner(identity[0], info, owner, group, descriptor);
    // Who may open a process: its user and the administrators.
    u32 *sd = sid_alloc(20 + 32 + (listed ? (u32)listed : 56));
    if (!sd) return 8;
    fill_owner(sd, identity[0], info, owner, group);
    u32 *acl = sd + 5 + (info & 1 ? 4 : 0) + (info & 2 ? 4 : 0);
    if (listed) {
        __builtin_memcpy(acl, own, (u32)listed);
    } else {
        standard_acl(acl, identity[0]);
        // PROCESS_ALL_ACCESS or all rights of stations and desktops
        acl[3] = acl[9] = type == 6 ? 0x1fffff : 0xf03ff;
    }
    sd[0] |= 4u << 16; // SE_DACL_PRESENT
    sd[4] = (u32)(acl - sd) * 4;
    if (dacl) *dacl = acl;
    *descriptor = sd;
    return 0;
}
int WIN(GetKernelObjectSecurity, 20)
GetKernelObjectSecurity(uintptr_t object, u32 info, void *out, u32 capacity, u32 *needed) {
    if (!needed) return error(87);
    *needed = 0;
    void *sd;
    u32 status = GetSecurityInfo(object, 6, info, NULL, NULL, NULL, NULL, &sd);
    if (status) return error(status);
    u32 size = GetSecurityDescriptorLength(sd);
    *needed = size;
    int ok = out && capacity >= size;
    if (ok) __builtin_memcpy(out, sd, size);
    sid_free(sd);
    return ok || error(122);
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
#include "private_security.h"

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

// WXE provisions one persistent local profile. Keep this path consistent
// with CSIDL_PROFILE and never map an unrelated token to the default user.
static const u16 local_profile[] = L"C:\\Users\\Default";
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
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
#ifndef _M_IX86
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

#include "session.h"
#include "absolute_sd.h"
#include "user_environment.h"

#ifdef _M_IX86
// WXE keeps one registry view per key and never copies between them.
u32 WIN(RegDisableReflectionKey, 4) RegDisableReflectionKey(u32 key) { return key ? 0 : 6; }
u32 WIN(GetExplicitEntriesFromAclA, 12) GetExplicitEntriesFromAclA(const WxeAcl *acl, u32 *count, void **entries) {
    (void)acl;
    if (!count || !entries) return 87;
    *count = 0;
    *entries = NULL;
    return 50;
}
#endif
